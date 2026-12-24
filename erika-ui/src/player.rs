//! Full-window playback with the existing desktop, television and phone controls.
//! Controls and settings overlay the picture without changing its geometry.
use crate::AppWindows;
use crate::assistant::{assistant_popover, assistant_popover_props};
use crate::Players;
use bern::prelude::*;
use erika_protocol::erika::{self, *};

#[bern::session]
pub struct PlayerDraft {
    pub touch_hidden: bool,
    pub brightness: f64,
    pub brightness_available: bool,
    pub brightness_active: bool,
    pub gesture_volume: f64,
    pub volume_active: bool,
    pub match_query: String,
    pub text: String,
    pub volume_open: bool,
    pub tracks_open: bool,
    pub rate_open: bool,
    pub enhancement_open: bool,
    /// Sub-page key inside the enhancement popover / Picture tab (`""` = root).
    pub enhancement_page: String,
    pub danmaku_open: bool,
    pub composer_open: bool,
    /// The television's danmaku field, in place of the seek bar.
    pub saying: bool,
    pub subtitle_file: MediaSource,
    pub subtitle_font_file: MediaSource,
    pub subtitle_font_family: String,
    pub danmaku_file: MediaSource,
    pub quick_block_word: String,
    /// The composer's hexadecimal color, when a plugin shows the field.
    pub color_hex: String,
    /// mpv-style layout zone hover states (desktop only).
    pub mpv_top_left_hovered: bool,
    pub mpv_top_right_hovered: bool,
    pub mpv_bottom_hovered: bool,
    /// Interactive seek & speed dial state for the mpv-style bottom bar.
    pub mpv_seek_value: f64,
    pub mpv_seek_active: bool,
    pub mpv_rate_drag: f64,
    pub mpv_rate_active: bool,
}

#[component]
pub fn player_enhancement_open_watcher(#[session] draft: PlayerDraft) -> impl View {
    ui! {
        Watch(value: draft.enhancement_open) => draft.enhancement_page.set("")
    }
}

#[component]
pub fn player_tab_watcher(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Watch(value: app.player.tab) => draft.enhancement_page.set("")
    }
}

#[component]
pub fn player_notice_toast(app: erika::Client) -> impl View {
    ui! {
        if let Some(notice) = app.notice {
            Toast(content: notice, key: app.notice_revision, duration: 3)
        }
    }
}

#[component]
pub fn player(
    app: erika::Client,
    players: Players,
    windows: AppWindows,
) -> impl View {
    ui! {
        Stack(appearance: dark, tint: text.primary, variant: player_black) {
            player_enhancement_open_watcher()
            player_tab_watcher(app: app)
            // Every device has the desktop's layout at its own size: the title
            // and its actions along the top, a long seek bar, and the controls
            // along the bottom from both corners, so nothing has to be learned
            // twice.
            if window.tv {
                Stack(under_bars: true) {
                    ScaleBox(width: 1280, height: 720) {
                        player_tv_scene(app: app, players: players)
                    }
                }
            } else if window.tabletop {
                player_tabletop(app: app, players: players, windows: windows)
            } else if window.short || window.compact || window.medium {
                Stack(under_bars: true, variant: player_black) {
                    ScaleBox(width: 844, height: 390) {
                        player_scene(app: app, players: players, windows: windows)
                    }
                }
            } else {
                // Under the title bar from the start: the window hides its
                // bars only once a frame that flew in has landed
                // (`arriving`), and the picture must not move then.
                Stack(under_bars: true, variant: player_black) {
                    Button(id: picture, label: tr! { "zh-Hans" => "播放或暂停画面", "en" => "Play or pause picture" }, variant: player_picture, idle_area: 1, window_drag: app.player.window_drag_anywhere) {
                        player_picture_content(app: app, players: players)
                        DoubleTap => windows.main.toggle_fullscreen()
                        ContextMenu {
                            MenuItem(
                                id: ctx_play_pause,
                                label: tr! { "zh-Hans" => "播放 / 暂停", "en" => "Play / Pause" },
                                icon: "play.fill",
                                shortcut: app.keys.play_pause
                            ) => app.toggle_pause()
                            MenuItem(id: ctx_seek_back, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }, icon: "gobackward.10", shortcut: app.keys.seek_back) => app.skip(-10.0)
                            MenuItem(id: ctx_seek_forward, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }, icon: "goforward.10", shortcut: app.keys.seek_forward) => app.skip(10.0)
                            MenuItem(id: ctx_prev, label: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, icon: "backward.end.fill", enabled: app.player.has_previous, shortcut: app.keys.previous_episode) => app.change_episode(-1)
                            MenuItem(id: ctx_next, label: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, icon: "forward.end.fill", enabled: app.player.has_next, shortcut: app.keys.next_episode) => app.change_episode(1)
                            Divider
                            MenuItem(id: ctx_speed_down, label: tr! { "zh-Hans" => "减速", "en" => "Slower" }, icon: "minus", shortcut: app.keys.speed_down) => app.step_speed(-1)
                            MenuItem(id: ctx_speed_up, label: tr! { "zh-Hans" => "加速", "en" => "Faster" }, icon: "plus", shortcut: app.keys.speed_up) => app.step_speed(1)
                            MenuItem(id: ctx_speed_reset, label: tr! { "zh-Hans" => "恢复原速", "en" => "Reset speed" }, icon: "speedometer", shortcut: app.keys.speed_reset) => app.reset_speed()
                            Divider
                            MenuItem(
                                id: ctx_danmaku,
                                label: tr! { "zh-Hans" => "显示 / 隐藏弹幕", "en" => "Toggle danmaku" },
                                icon: "text.bubble",
                                enabled: build.modules.danmaku && app.features.danmaku,
                                shortcut: app.keys.toggle_danmaku
                            ) => app.set_preference("show_danmaku", !app.preferences.show_danmaku)
                            MenuItem(id: ctx_screenshot, label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, icon: "camera", shortcut: app.keys.screenshot) => app.screenshot()
                            MenuItem(id: ctx_mute, label: tr! { "zh-Hans" => "静音 / 取消静音", "en" => "Toggle mute" }, icon: "speaker.slash.fill", shortcut: app.keys.mute) => app.toggle_mute()
                            MenuItem(id: ctx_debug_hud, label: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }, icon: "info.circle", shortcut: app.keys.toggle_debug_hud) => app.toggle_debug_hud()
                            MenuItem(
                                id: ctx_fullscreen,
                                label: tr! { "zh-Hans" => "切换全屏", "en" => "Toggle full screen" },
                                icon: "viewfinder",
                                shortcut: app.keys.fullscreen
                            ) => windows.main.toggle_fullscreen()
                            Divider
                            MenuItem(id: ctx_settings, label: tr! { "zh-Hans" => "播放设置…", "en" => "Playback settings…" }, icon: "slider.horizontal.3") => app.player_panel(true)
                            MenuItem(
                                id: ctx_minimize,
                                label: tr! { "zh-Hans" => "收起播放器", "en" => "Minimize player" },
                                icon: "chevron.down",
                                enabled: (build.modules.anime && app.features.anime) || (build.modules.library && app.features.library) || (build.modules.downloads && app.features.downloads) || app.chat.enabled
                            ) => app.minimize()
                            MenuItem(id: ctx_close, label: tr! { "zh-Hans" => "停止播放", "en" => "Stop playback" }, icon: "xmark") => app.close_player()
                        }
                    } => app.toggle_pause()
                    player_desktop_hud(app: app, windows: windows)
                }
            }
            if !window.tv {
                Shortcut(key: app.keys.play_pause) => app.toggle_pause()
            }
            Shortcut(key: app.keys.mute) => app.toggle_mute()
            Shortcut(key: app.keys.toggle_debug_hud) => app.toggle_debug_hud()
            Shortcut(key: app.keys.speed_down) => app.step_speed(-1)
            Shortcut(key: app.keys.speed_up) => app.step_speed(1)
            Shortcut(key: app.keys.speed_reset) => app.reset_speed()
            player_notice_toast(app: app)
        }
    }
}

#[component]
pub fn player_scene(
    app: erika::Client,
    players: Players,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Stack(variant: player_black, width: if window.short || window.compact || window.medium { 844 } else { 1280 }, height: if window.short || window.compact || window.medium { 390 } else { 800 }, align: top_leading) {
            // The video keeps its full-window, aspect-fit geometry while
            // controls and settings appear above it. Bleed reaches the window
            // edges even when its aspect ratio differs from the design scene.
            Positioned(x: 0, y: 0, width: if window.short || window.compact || window.medium { 844 } else { 1280 }, height: if window.short || window.compact || window.medium { 390 } else { 800 }, bleed: true) {
                // The controls hide a second after a mouse comes to rest on
                // the picture, and stay while it is anywhere else.
                if window.touch {
                    Stack {
                        player_picture_content(app: app, players: players)
                        player_touch_gestures(app: app, half_width: if window.short || window.compact || window.medium { 422.0 } else { 640.0 }, hud_x: if window.short || window.compact || window.medium { 322.0 } else { 540.0 }, height: if window.short || window.compact || window.medium { 390.0 } else { 800.0 })
                    }
                } else {
                    Button(id: picture, label: tr! { "zh-Hans" => "播放或暂停画面", "en" => "Play or pause picture" }, variant: player_picture, idle_area: 1, window_drag: app.player.window_drag_anywhere) {
                        player_picture_content(app: app, players: players)
                        DoubleTap => windows.main.toggle_fullscreen()
                    } => app.toggle_pause()
                }
            }
            if app.player.hud_layout == PlayerHudLayout::Mpv {
                if (if window.touch { !draft.touch_hidden } else { !window.idle }) || app.matching.open || app.player.panel || draft.volume_open || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open || draft.mpv_seek_active || draft.mpv_rate_active {
                    Positioned(x: if window.short || window.compact || window.medium { 12 } else { 35 }, y: if window.short || window.compact || window.medium { 6 } else { 22 }, width: if window.short || window.compact || window.medium { 820 } else { 1210 }, height: 64, appear: top_bar_in, disappear: top_bar_out) {
                        player_top(app: app, desktop: false)
                    }
                    Positioned(x: 0, y: if window.short || window.compact || window.medium { 270 } else { 680 }, width: if window.short || window.compact || window.medium { 844 } else { 1280 }, height: 120, bleed: true, appear: controls_in, disappear: controls_out) {
                        Column(gap: 0) {
                            Spacer
                            Row(padding_x: 12) {
                                player_mpv_controls(app: app, windows: windows)
                            }
                            player_danmaku_density_overlay(app: app)
                            player_mpv_timeline(app: app)
                        }
                    }
                }
            } else if (if window.touch { !draft.touch_hidden } else { !window.idle }) || app.matching.open || app.player.panel || draft.volume_open || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open {
                Positioned(x: if window.short || window.compact || window.medium { 12 } else { 35 }, y: if window.short || window.compact || window.medium { 6 } else { 22 }, width: if window.short || window.compact || window.medium { 820 } else { 1210 }, height: 64, appear: top_bar_in, disappear: top_bar_out) {
                    player_top(app: app, desktop: false)
                }
                Positioned(x: if window.short || window.compact || window.medium { 80 } else { 103 }, y: if window.short || window.compact || window.medium { 258.125 } else { 668.125 }, width: if window.short || window.compact || window.medium { 684 } else { 1074 }, height: 60, animate: hero, appear: controls_in, disappear: controls_out) {
                    player_timeline(app: app, width: if window.short || window.compact || window.medium { 684.0 } else { 1074.0 }, end: if window.short || window.compact || window.medium { 698.0 } else { 1088.0 })
                }
                Positioned(x: if window.short || window.compact || window.medium { 12 } else { 35 }, y: if window.short || window.compact || window.medium { 316 } else { 726 }, width: if window.short || window.compact || window.medium { 820 } else { 1210 }, height: 64, animate: hero, appear: controls_in, disappear: controls_out) {
                    player_controls(app: app, windows: windows)
                }
            }
            if app.player.skip_kind != SkipKind::None {
                Positioned(x: if window.short || window.compact || window.medium { 521 } else { 957 }, y: if window.short || window.compact || window.medium { 198 } else { 608 }, width: 220, height: 40) {
                    player_skip_button(app: app)
                }
            }
        }
    }
}

#[component]
pub fn player_desktop_top_bar(
    app: erika::Client,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        if !window.idle || app.matching.open || app.player.panel || draft.volume_open || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open {
            Column(gap: 0, variant: player_top_wrap, appear: top_bar_in, disappear: top_bar_out) {
                player_top(app: app, desktop: true)
            }
        }
    }
}

#[component]
pub fn player_desktop_skip_row(app: erika::Client) -> impl View {
    ui! {
        if app.player.skip_kind != SkipKind::None {
            Column(gap: 0) {
                Row(padding_x: 20) {
                    Spacer
                    player_skip_button(app: app)
                }
                Canvas(height: 12)
            }
        }
    }
}

#[component]
pub fn player_desktop_bottom_bar(
    app: erika::Client,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        if !window.idle || app.matching.open || app.player.panel || draft.volume_open || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open {
            Column(gap: 4, padding_x: 20, appear: controls_in, disappear: controls_out) {
                player_desktop_timeline(app: app)
                player_controls(app: app, windows: windows)
                Canvas(height: 10)
            }
        }
    }
}

#[component]
pub fn player_desktop_hud(
    app: erika::Client,
    windows: AppWindows,
) -> impl View {
    ui! {
        match app.player.hud_layout {
            PlayerHudLayout::Default => {
                Column(gap: 0) {
                    player_desktop_top_bar(app: app)
                    Spacer
                    player_desktop_skip_row(app: app)
                    player_desktop_bottom_bar(app: app, windows: windows)
                }
            }
            PlayerHudLayout::Mpv => {
                player_mpv_desktop_hud(app: app, windows: windows)
            }
        }
    }
}

/// mpv-style modular desktop HUD: top-left, top-right and bottom zones each
/// reveal only on pointer hover (or while an anchored popover/drag is active).
#[component]
pub fn player_mpv_desktop_hud(
    app: erika::Client,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Column(gap: 0) {
            player_top_back_shortcut(app: app)
            Shortcut(key: app.keys.seek_back) => app.skip(-10.0)
            Shortcut(key: app.keys.seek_forward) => app.skip(10.0)
            Shortcut(key: app.keys.screenshot) => app.screenshot()
            if build.modules.danmaku && app.features.danmaku {
                Shortcut(key: app.keys.toggle_danmaku) => app.set_preference("show_danmaku", !app.preferences.show_danmaku)
            }
            if !window.short {
                Shortcut(key: app.keys.fullscreen) => windows.main.toggle_fullscreen()
            }
            Row(gap: 0, align: top) {
                Stack(align: top_leading) {
                    Hover(hovered: draft.mpv_top_left_hovered)
                    Canvas(width: 280, height: 56)
                    if draft.mpv_top_left_hovered {
                        Column(gap: 0, variant: player_top_wrap, appear: top_bar_in, disappear: top_bar_out) {
                            Row(gap: 0, variant: player_top_row, align: top) {
                                player_top_leading(app: app, desktop: true)
                            }
                        }
                    }
                }
                Spacer
                Stack(align: top_trailing) {
                    Hover(hovered: draft.mpv_top_right_hovered)
                    Canvas(width: 320, height: 56)
                    if draft.mpv_top_right_hovered || app.matching.open || app.player.panel || draft.volume_open {
                        Column(gap: 0, variant: player_top_wrap, appear: top_bar_in, disappear: top_bar_out) {
                            Row(gap: 0, variant: player_top_row, align: top) {
                                player_top_trailing(app: app, desktop: true)
                            }
                        }
                    }
                }
            }
            Spacer
            player_desktop_skip_row(app: app)
            Stack(align: bottom) {
                Hover(hovered: draft.mpv_bottom_hovered)
                Canvas(height: 28)
                if draft.mpv_bottom_hovered || draft.mpv_seek_active || draft.mpv_rate_active || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open {
                    Column(gap: 0, appear: controls_in, disappear: controls_out) {
                        Row(padding_x: 16) {
                            player_mpv_controls(app: app, windows: windows)
                        }
                        player_danmaku_density_overlay(app: app)
                        player_mpv_timeline(app: app)
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_picture_still(app: erika::Client) -> impl View {
    ui! {
        Image(source: app.still, width: 1280, height: 720, corner: 0, fit: cover, label: app.title, hero: frame, hero_key: app.title, animate: hero)
    }
}

#[component]
pub fn player_video_surface(app: erika::Client, players: Players) -> impl View {
    ui! {
        Video(id: video, player: players.video, label: app.title, controls: none, sizing: fill, fit: contain, corner: 0)
    }
}

#[component]
pub fn player_picture_content(
    app: erika::Client,
    players: Players,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
                    Stack {
                        ScaleBox(width: 1280, height: 720) {
                            player_picture_still(app: app)
                        }
                        // Give liberika the whole window: it fits the video and
                        // subtitles inside it, while danmaku can cross the bars.
                        // Only wait for the hero still to land when entering via
                        // a flying transition (`flies_in`); direct/local opens
                        // mount the video immediately with zero artificial delay.
                        if app.video {
                            if app.player.flies_in {
                                Stack(appear: video_in, appear_delay: 0.4) {
                                    player_video_surface(app: app, players: players)
                                }
                            } else {
                                player_video_surface(app: app, players: players)
                            }
                        }
                        ScaleBox(width: 1280, height: 720) {
                            player_overlays(app: app)
                        }
                        // What plugins draw along the bottom edge. In mpv-style
                        // layout, once the bottom bar raises into view it hosts
                        // both the raised needle bar and the density curve, so
                        // hide the resting strip to avoid drawing them twice.
                        if app.video && !(app.player.hud_layout == PlayerHudLayout::Mpv && ((if window.short || window.compact || window.medium { (if window.touch { !draft.touch_hidden } else { !window.idle }) || app.matching.open || app.player.panel || draft.volume_open } else { draft.mpv_bottom_hovered }) || draft.mpv_seek_active || draft.mpv_rate_active || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open)) {
                            ScaleBox(width: 1280, height: 800) {
                                Stack(width: 1280, height: 800, align: top_leading) {
                                    Positioned(x: 0, y: 778, width: 1280, height: 22, bleed: true) {
                                        player_plugin_overlays(app: app)
                                    }
                                }
                            }
                        }
                    }
    }
}

#[component]
pub fn player_touch_gestures(
    app: erika::Client,
    half_width: f64,
    hud_x: f64,
    height: f64,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Stack(align: top_leading) {
            ScreenBrightness(value: draft.brightness, available: draft.brightness_available)
            if !draft.volume_active {
                Watch(value: app.player.volume) => draft.gesture_volume.set(app.player.volume)
            }
            Positioned(x: 0, y: 0, width: half_width, height: height, bleed: true) {
                if draft.brightness_available {
                    Swipe(id: brightness_swipe, label: tr! { "zh-Hans" => "亮度", "en" => "Brightness" }, value: draft.brightness, min: 0, max: 1, distance: 300, continuous: true, active: draft.brightness_active) {
                        player_touch_tap(app: app, width: half_width, height: height, right: false)
                    }
                } else {
                    player_touch_tap(app: app, width: half_width, height: height, right: false)
                }
            }
            Positioned(x: half_width, y: 0, width: half_width, height: height, bleed: true) {
                Swipe(id: volume_swipe, label: tr! { "zh-Hans" => "音量", "en" => "Volume" }, value: draft.gesture_volume, min: 0, max: 1, distance: 300, continuous: true, active: draft.volume_active) {
                    player_touch_tap(app: app, width: half_width, height: height, right: true)
                    OnCommit => app.set_player_number("volume", draft.gesture_volume)
                } => app.preview_player_volume(draft.gesture_volume)
            }
            if draft.brightness_active || draft.volume_active {
                Positioned(x: hud_x, y: 76, width: 200, height: 44) {
                    Row(gap: 12, align: center) {
                        if draft.brightness_active {
                            Label(title: tr! { "zh-Hans" => "亮度", "en" => "Brightness" }, icon: "sun.max.fill", display: icon)
                            Progress(label: tr! { "zh-Hans" => "亮度", "en" => "Brightness" }, value: draft.brightness, total: 1)
                        } else {
                            Label(title: tr! { "zh-Hans" => "音量", "en" => "Volume" }, icon: "speaker.wave.2", display: icon)
                            Progress(label: tr! { "zh-Hans" => "音量", "en" => "Volume" }, value: draft.gesture_volume, total: 1)
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_touch_tap(
    app: erika::Client,
    width: f64,
    height: f64,
    right: bool,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        if right {
            Button(id: right_touch_picture, label: tr! { "zh-Hans" => "显示或隐藏播放控制", "en" => "Show or hide playback controls" }, variant: player_picture) {
                Canvas(width: width, height: height)
                DoubleTap => app.toggle_pause()
            } => draft.touch_hidden.set(!draft.touch_hidden)
        } else {
            Button(id: left_touch_picture, label: tr! { "zh-Hans" => "显示或隐藏播放控制", "en" => "Show or hide playback controls" }, variant: player_picture) {
                Canvas(width: width, height: height)
                DoubleTap => app.toggle_pause()
            } => draft.touch_hidden.set(!draft.touch_hidden)
        }
    }
}

/// A foldable resting half open (design 3.1, `tent`): the picture fills the
/// top half, out of reach, and the desktop's rows the bottom half, so the
/// picture never steps back.
#[component]
pub fn player_tabletop(
    app: erika::Client,
    players: Players,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Column(gap: 0) {
            Stack(variant: player_black) {
                if app.video {
                    Video(id: video_tabletop, player: players.video, label: app.title, controls: none, sizing: fill, fit: contain, corner: 0)
                }
                if window.touch {
                    ScaleBox(width: 720, height: 405) {
                        player_touch_gestures(app: app, half_width: 360.0, hud_x: 260.0, height: 405.0)
                    }
                }
            }
            ScaleBox(width: 720, height: 300) {
                Stack(width: 720, height: 300, align: top_leading) {
                    if !window.touch || !draft.touch_hidden || app.matching.open || app.player.panel || draft.volume_open || draft.tracks_open || draft.rate_open || draft.enhancement_open || draft.danmaku_open || draft.composer_open {
                        Positioned(x: 12, y: 6, width: 696, height: 64) {
                            player_top(app: app, desktop: false)
                        }
                        Positioned(x: 80, y: 128, width: 560, height: 60) {
                            player_timeline(app: app, width: 560.0, end: 574.0)
                        }
                        Positioned(x: 12, y: 196, width: 696, height: 64) {
                            player_controls(app: app, windows: windows)
                        }
                    }
                }
            }
        }
    }
}

/// The television's controls overlay a fixed 1280 × 720 picture. With
/// controls hidden the picture holds the remote: left/right skip 10 seconds,
/// select pauses, and Back leaves settings before leaving the player.
#[component]
pub fn player_tv_scene(
    app: erika::Client,
    players: Players,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Stack(variant: player_black, width: 1280, height: 720, align: top_leading) {
            Positioned(x: 0, y: 0, width: 1280, height: 720, bleed: true) {
                Stack {
                    player_picture_still(app: app)
                    if app.video {
                        Video(id: video_tv, player: players.video, label: app.title, controls: none, sizing: fill, fit: contain, corner: 0, appear: video_in, appear_delay: 0.4)
                    }
                    ScaleBox(width: 1280, height: 720) {
                        player_overlays(app: app)
                    }
                    // What plugins draw along the bottom edge.
                    if app.video {
                        ScaleBox(width: 1280, height: 720) {
                            Stack(width: 1280, height: 720, align: top_leading) {
                                Positioned(x: 0, y: 698, width: 1280, height: 22, bleed: true) {
                                    player_plugin_overlays(app: app)
                                }
                            }
                        }
                    }
                }
            }
            if !window.idle || app.paused || app.matching.open || app.player.panel || draft.enhancement_open || draft.saying {
                // The controls stay readable over a bright picture: black, the
                // text of the light appearance, as a television's canvas has
                // no color of its own.
                Positioned(x: 0, y: 0, width: 1280, height: 160) {
                    Stack(appearance: light) {
                        Canvas(height: 160) {
                            Shape(kind: rect, corner: 0, fill: text.primary, fade: down, opacity: 0.6)
                        }
                    }
                }
                // Inside what a television's edge may cut off.
                Positioned(x: 56, y: 40, width: 1168, height: 52, appear: top_bar_in, disappear: top_bar_out) {
                    player_tv_top(app: app)
                }
                Positioned(x: 0, y: 500, width: 1280, height: 220) {
                    Stack(appearance: light) {
                        Canvas(height: 220) {
                            Shape(kind: rect, corner: 0, fill: text.primary, fade: up, opacity: 0.75)
                        }
                    }
                }
                Positioned(x: 64, y: 560, width: 1152, height: 44, animate: hero, appear: controls_in, disappear: controls_out) {
                    Stack {
                        if draft.saying {
                            // 「发弹幕」: the field in the seek bar's place; the
                            // system's keyboard takes the remote's dictation.
                            FocusRegion {
                                Row(gap: 8, align: center) {
                                    Stack(variant: player_overlay, enabled: !app.player.sending_danmaku) {
                                        TextInput(id: danmaku_text_tv, label: tr! { "zh-Hans" => "发弹幕", "en" => "Send danmaku" }, label_hidden: true, prompt: tr! { "zh-Hans" => "发个友善的弹幕…", "en" => "Say something kind…" }, value: draft.text, clear_key: app.player.danmaku_sent_revision) => app.send_danmaku(draft.text)
                                    }
                                    PopoverButton(id: danmaku_color_tv, icon: "paintpalette", label: tr! { "zh-Hans" => "弹幕颜色", "en" => "Danmaku color" }) {
                                        Stack(appearance: dark, tint: text.primary) {
                                            Column(gap: 12, width: 320, padding: 10) {
                                                Text(content: tr! { "zh-Hans" => "弹幕颜色", "en" => "Danmaku color" }, style: title3)
                                                player_danmaku_colors(app: app)
                                            }
                                        }
                                    }
                                    IconButton(id: unsay_tv, icon: "xmark", label: tr! { "zh-Hans" => "收起", "en" => "Close" }, height: 40) => draft.saying.set(false)
                                }
                            }
                        } else {
                            Stack(variant: player_overlay) {
                                Row(gap: 12, align: center) {
                                    Stack(variant: player_text) { player_elapsed_text(app: app) }
                                    // Left and right on the focused bar: 10 seconds
                                    // of a 24-minute episode.
                                    Slider(id: position_tv, appearance: dark, tint: text.primary, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }, label_hidden: true, current: app.progress, min: 0, max: 1, step: 0.00694) => app.seek(app.progress)
                                    Stack(variant: player_secondary) { player_duration_text(app: app) }
                                }
                            }
                        }
                    }
                }
                Positioned(x: 64, y: 624, width: 1152, height: 56, animate: hero, appear: controls_in, disappear: controls_out) {
                    player_tv_controls(app: app)
                }
            } else {
                // With the controls hidden the picture holds the remote's
                // focus, as tvOS's own player: select pauses or plays and
                // brings the controls, left and right skip 10 seconds.
                Positioned(x: 0, y: 0, width: 1280, height: 720) {
                    Button(id: picture_tv, label: tr! { "zh-Hans" => "播放或暂停画面", "en" => "Play or pause picture" }, variant: remote_surface, default_focus: true) {
                        Stack(width: 1280, height: 720) {}
                    } => app.toggle_pause()
                }
                Shortcut(key: app.keys.seek_back) => app.skip(-10.0)
                Shortcut(key: app.keys.seek_forward) => app.skip(10.0)
            }
            Shortcut(key: app.keys.play_pause) => app.toggle_pause()
            if draft.enhancement_open && draft.enhancement_page != "" {
                Shortcut(key: app.keys.back) => draft.enhancement_page.set("")
            } else if draft.enhancement_open {
                Shortcut(key: app.keys.back) => draft.enhancement_open.set(false)
            } else if app.player.panel && app.player.tab == PlayerTab::Picture && draft.enhancement_page != "" {
                Shortcut(key: app.keys.back) => draft.enhancement_page.set("")
            } else if app.player.panel {
                Shortcut(key: app.keys.back) => app.player_panel(false)
            } else if !(build.modules.anime && app.features.anime) && !(build.modules.library && app.features.library) && !(build.modules.downloads && app.features.downloads) && !app.chat.enabled {
                Shortcut(key: app.keys.back) => app.return_to_frame()
            } else if app.preferences.player_back == PlayerBackAction::Close {
                Shortcut(key: app.keys.back) => app.close_player()
            } else {
                Shortcut(key: app.keys.back) => app.minimize()
            }
            if app.player.skip_kind != SkipKind::None {
                Positioned(x: 1004, y: 490, width: 220, height: 44) {
                    player_skip_button(app: app)
                }
            }
        }
    }
}

/// The television's bar (`.ff-tv .p-top`, 52 tall, 56 in): the title with
/// its episode, then danmaku matching, picture in picture, the settings
/// and screenshot; no volume or full screen, which the remote and the television
/// have.
#[component]
pub fn player_tv_top(app: erika::Client) -> impl View {
    ui! {
        Row(gap: 12, height: 52, align: center) {
            Stack(variant: player_overlay) {
                Column(gap: 2) {
                    Stack(variant: player_text) { Text(content: app.title, style: title3, lines: 1) }
                    Stack(variant: player_secondary) { Text(content: app.subtitle, style: caption, lines: 1) }
                }
            }
            Spacer
            ControlGroup(label: tr! { "zh-Hans" => "播放选项", "en" => "Playback options" }, height: 46) {
                if (build.modules.danmaku && app.features.danmaku) {
                    PopoverButton(id: match_danmaku_tv, icon: "link", label: tr! { "zh-Hans" => "弹幕匹配", "en" => "Match danmaku" }, open: app.matching.open) {
                        Stack(appearance: dark, tint: text.primary) { player_matching(app: app) }
                    } => app.show_matching(app.matching.open)
                }
                PopoverButton(id: settings_tv, icon: "slider.horizontal.3", label: tr! { "zh-Hans" => "播放设置", "en" => "Playback settings" }, open: app.player.panel) {
                    Stack(appearance: dark, tint: text.primary) {
                        player_panel(app: app)
                    }
                } => app.player_panel(app.player.panel)
                IconButton(id: screenshot_tv, label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, icon: "camera") => app.screenshot()
            }
        }
    }
}

/// The television's controls (`.p-ctl`, a grid of 1fr auto 1fr): danmaku
/// and 「发弹幕」 at the start, the transport in the middle, subtitles,
/// speed and enhancement at the end.
#[component]
pub fn player_tv_controls(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Row(gap: 14, align: center, height: 56) {
            if app.player.episodes {
                IconButton(id: previous_tv, icon: "backward.end.fill", height: 46, label: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, enabled: app.player.has_previous) => app.change_episode(-1)
            }
            IconButton(id: rewind_tv, icon: "gobackward.10", font_size: 20, height: 46, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }) => app.skip(-10.0)
            if app.paused {
                IconButton(id: play_tv, icon: "play.fill", font_size: 24, height: 56, prominence: prominent, default_focus: true, label: tr! { "zh-Hans" => "播放", "en" => "Play" }) => app.toggle_pause()
            } else {
                IconButton(id: pause_tv, icon: "pause.fill", font_size: 24, height: 56, prominence: prominent, default_focus: true, label: tr! { "zh-Hans" => "暂停", "en" => "Pause" }) => app.toggle_pause()
            }
            IconButton(id: forward_tv, icon: "goforward.10", font_size: 20, height: 46, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }) => app.skip(10.0)
            if app.player.episodes {
                IconButton(id: next_tv, icon: "forward.end.fill", height: 46, label: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, enabled: app.player.has_next) => app.change_episode(1)
            }
            if (build.modules.danmaku && app.features.danmaku) {
                SplitButton(id: danmaku_tv, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, more_label: tr! { "zh-Hans" => "弹幕参数", "en" => "Danmaku options" }, icon: "text.bubble", checked: app.preferences.show_danmaku, shape: capsule, height: 46) {
                    player_danmaku_quick(app: app)
                } => app.set_preference("show_danmaku", app.preferences.show_danmaku)
                if (build.modules.danmaku && app.features.danmaku) {
                    Button(id: say_tv, label: tr! { "zh-Hans" => "发弹幕", "en" => "Send Danmaku" }, icon: "paperplane", shape: capsule, height: 46) => draft.saying.set(true)
                }
            }
            Spacer
            player_tv_subtitle_menu(app: app)
            Picker(id: rate_tv, label: tr! { "zh-Hans" => "倍速", "en" => "Speed" }, selected: app.preferences.speed, label_hidden: true, style: menu, shape: capsule, height: 46) => app.set_speed(app.preferences.speed)
            if (build.modules.enhance && app.features.enhance) {
                PopoverButton(id: enhancement_tv, icon: "sparkles", label: tr! { "zh-Hans" => "画质增强", "en" => "Enhancement" }, shape: capsule, height: 46, presented: draft.enhancement_open) {
                    Stack(appearance: dark, tint: text.primary) {
                        player_enhancement_menu(app: app)
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_overlays(app: erika::Client) -> impl View {
    ui! {
        Stack(width: 1280, height: 720, align: top_leading) {
            if app.player.feedback {
                Positioned(x: 596, y: 316, width: 88, height: 88, appear: player_feedback_in, disappear: fade) {
                    Stack(variant: player_ambient) {
                        Stack(variant: player_overlay) {
                            if app.paused {
                                Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "暂停", "en" => "Pause" }, icon: "pause.fill", display: icon, font_size: 44) }
                            } else {
                                Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, font_size: 44) }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_top_back_shortcut(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        if draft.enhancement_open && draft.enhancement_page != "" {
            Shortcut(key: app.keys.back) => draft.enhancement_page.set("")
        } else if draft.enhancement_open {
            Shortcut(key: app.keys.back) => draft.enhancement_open.set(false)
        } else if draft.tracks_open {
            Shortcut(key: app.keys.back) => draft.tracks_open.set(false)
        } else if draft.rate_open {
            Shortcut(key: app.keys.back) => draft.rate_open.set(false)
        } else if draft.danmaku_open {
            Shortcut(key: app.keys.back) => draft.danmaku_open.set(false)
        } else if draft.composer_open {
            Shortcut(key: app.keys.back) => draft.composer_open.set(false)
        } else if draft.volume_open {
            Shortcut(key: app.keys.back) => draft.volume_open.set(false)
        } else if app.player.panel && app.player.tab == PlayerTab::Picture && draft.enhancement_page != "" {
            Shortcut(key: app.keys.back) => draft.enhancement_page.set("")
        } else if app.player.panel {
            Shortcut(key: app.keys.back) => app.player_panel(false)
        } else if !(build.modules.anime && app.features.anime) && !(build.modules.library && app.features.library) && !(build.modules.downloads && app.features.downloads) && !app.chat.enabled {
            Shortcut(key: app.keys.back) => app.return_to_frame()
        } else if app.preferences.player_back == PlayerBackAction::Close {
            Shortcut(key: app.keys.back) => app.close_player()
        } else {
            Shortcut(key: app.keys.back) => app.minimize()
        }
    }
}

#[component]
pub fn player_top_back_button(app: erika::Client, desktop: bool) -> impl View {
    ui! {
        Stack(variant: player_buttons_ambient) {
            Stack(variant: player_buttons) {
                ControlGroup(height: 40) {
                    // With no sidebar to shrink into, the picture goes back into
                    // the empty frame (design 10.2).
                    if !(build.modules.anime && app.features.anime) && !(build.modules.library && app.features.library) && !(build.modules.downloads && app.features.downloads) && !app.chat.enabled {
                        IconButton(id: back_to_frame, icon: "chevron.left", font_size: 16, label: tr! { "zh-Hans" => "返回", "en" => "Back" }) => app.return_to_frame()
                    } else if app.preferences.player_back == PlayerBackAction::Close {
                        IconButton(id: back_close, icon: "chevron.left", font_size: 16, label: tr! { "zh-Hans" => "退出播放", "en" => "Exit playback" }) => app.close_player()
                    } else {
                        IconButton(id: back, icon: "chevron.left", font_size: 16, label: tr! { "zh-Hans" => "返回", "en" => "Back" }) => app.minimize()
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_top_tools(
    app: erika::Client,
    desktop: bool,
    #[session] draft: PlayerDraft,
    #[session] shell: crate::ErikaDraft,
) -> impl View {
    ui! {
        Stack(variant: player_buttons_ambient) {
            Stack(variant: player_buttons) {
                ControlGroup(label: tr! { "zh-Hans" => "播放器工具", "en" => "Player tools" }, height: 40) {
                    if app.chat.enabled {
                        if window.compact || window.unfolded || (window.touch && !window.keyboard) {
                            IconButton(id: ask_playing, icon: "erika-ui/assets/assistant.svg", font_size: 20, label: tr! { "zh-Hans" => "询问当前播放内容", "en" => "Ask about this episode" }) => shell.assistant_context.set(app.title)
                        } else {
                            PopoverButton(id: playback_assistant, icon: "erika-ui/assets/assistant.svg", font_size: 20, label: tr! { "zh-Hans" => "询问当前播放内容", "en" => "Ask about this episode" }, placement: below) {
                                assistant_popover(app: app, context: app.title, library: false)
                            }
                        }
                    }
                    if app.player.muted {
                        IconButton(id: top_unmute, icon: "speaker.slash.fill", font_size: 16, label: tr! { "zh-Hans" => "取消静音", "en" => "Unmute" }) => app.toggle_mute()
                    }
                    PopoverButton(id: volume, icon: "speaker.wave.2", font_size: 16, label: tr! { "zh-Hans" => "音量", "en" => "Volume" }, presented: draft.volume_open) {
                        Stack(appearance: dark, tint: text.primary) {
                            Column(gap: 12, width: 240, padding: 8) {
                                Row(align: center) {
                                    Text(content: tr! { "zh-Hans" => "音量", "en" => "Volume" }) Spacer
                                    if app.player.muted {
                                        Text(content: tr! { "zh-Hans" => "已静音", "en" => "Muted" })
                                    } else {
                                        Text(content: tr! { "zh-Hans" => "{value}%", "en" => "{value}%"; value: app.player.volume_percent })
                                    }
                                }
                                Row(gap: 8, align: center) {
                                    if app.player.muted {
                                        IconButton(id: volume_unmute, icon: "speaker.slash.fill", label: tr! { "zh-Hans" => "取消静音", "en" => "Unmute" }, prominence: plain) => app.toggle_mute()
                                    } else {
                                        IconButton(id: volume_mute, icon: "speaker.wave.2", label: tr! { "zh-Hans" => "静音", "en" => "Mute" }, prominence: plain) => app.toggle_mute()
                                    }
                                    Slider(id: volume_level, label: tr! { "zh-Hans" => "音量", "en" => "Volume" }, label_hidden: true, current: app.player.volume, continuous: true, min: 0, max: 1) => app.set_player_number("volume", app.player.volume)
                                }
                            }
                        }
                    }
                    if (build.modules.danmaku && app.features.danmaku) {
                        PopoverButton(id: match_danmaku, icon: "link", font_size: 16, label: tr! { "zh-Hans" => "弹幕匹配", "en" => "Match danmaku" }, open: app.matching.open) {
                            Stack(appearance: dark, tint: text.primary) { player_matching(app: app) }
                        } => app.show_matching(app.matching.open)
                    }
                    PopoverButton(id: settings, icon: "slider.horizontal.3", font_size: 16, label: tr! { "zh-Hans" => "播放设置", "en" => "Playback settings" }, open: app.player.panel) {
                        Stack(appearance: dark, tint: text.primary) { player_panel(app: app) }
                    } => app.player_panel(app.player.panel)
                    IconButton(id: screenshot, label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, icon: "camera", font_size: 16, shortcut: app.keys.screenshot) => app.screenshot()
                }
            }
        }
    }
}

/// Modular top-left cluster (window leading inset, back button, title).
#[component]
pub fn player_top_leading(app: erika::Client, desktop: bool) -> impl View {
    ui! {
        if desktop {
            Row(gap: 0, align: top) {
                if !window.fullscreen {
                    WindowButtons
                }
                Row(variant: player_top_left, align: top) {
                    player_top_back_button(app: app, desktop: true)
                    Stack(variant: player_ambient) {
                        Stack(variant: player_overlay) {
                            Column(gap: 1, variant: player_title) {
                                Stack(variant: player_text) { Text(content: app.title, style: title3, lines: 1) }
                                Stack(variant: player_secondary) { Text(content: app.subtitle, style: caption, lines: 1) }
                            }
                        }
                    }
                }
            }
        } else {
            Row(gap: 12, align: center) {
                player_top_back_button(app: app, desktop: false)
                Stack(variant: player_ambient) {
                    Stack(variant: player_overlay) {
                        Column(gap: 1, padding_x: 4) {
                            Stack(variant: player_text) { Text(content: app.title, style: title3, lines: 1) }
                            Stack(variant: player_secondary) { Text(content: app.subtitle, style: caption, lines: 1) }
                        }
                    }
                }
            }
        }
    }
}

/// Modular top-right cluster (assistant, volume, danmaku match, settings, screenshot).
#[component]
pub fn player_top_trailing(app: erika::Client, desktop: bool) -> impl View {
    ui! {
        if desktop {
            Row(gap: 0, align: top) {
                player_top_tools(app: app, desktop: true)
                if !window.fullscreen {
                    Stack(variant: player_buttons_ambient) {
                        Stack(variant: player_buttons) {
                            WindowButtons(edge: trailing)
                        }
                    }
                }
            }
        } else {
            player_top_tools(app: app, desktop: false)
        }
    }
}

#[component]
pub fn player_top(app: erika::Client, desktop: bool, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        if desktop {
            Row(gap: 0, variant: player_top_row, align: top) {
                player_top_back_shortcut(app: app)
                player_top_leading(app: app, desktop: true)
                Spacer
                player_top_trailing(app: app, desktop: true)
            }
        } else {
            Row(gap: 0, height: 64, align: center) {
                player_top_back_shortcut(app: app)
                player_top_leading(app: app, desktop: false)
                Spacer
                player_top_trailing(app: app, desktop: false)
            }
        }
    }
}

/// Leaf elapsed-time label so 250 ms playback ticks do not invalidate
/// surrounding timeline chrome or chapter lists.
#[component]
pub fn player_elapsed_text(app: erika::Client) -> impl View {
    ui! {
        Text(content: tr! { "zh-Hans" => "{time, duration, mm:ss}", "en" => "{time, duration, mm:ss}"; time: app.elapsed }, style: caption2)
    }
}

/// Leaf remaining-time label (`-mm:ss`) for the mpv-style raised timeline.
#[component]
pub fn player_mpv_remaining_text(app: erika::Client) -> impl View {
    ui! {
        Text(
            content: tr! {
                "zh-Hans" => "-{time, duration, mm:ss}",
                "en" => "-{time, duration, mm:ss}";
                time: app.remaining
            },
            style: caption2
        )
    }
}

/// Vertical playhead needle on the raised mpv-style bar: shows only the needle
/// in the progress strip's theme color instead of filling the entire left side.
#[component]
pub fn player_mpv_needle(app: erika::Client) -> impl View {
    ui! {
        Rail(axis: horizontal) {
            match app.player.progress_strip_color {
                PluginColor::Accent => {
                    Canvas(at: app.progress, width: 2.5, height: 32, label: tr! { "zh-Hans" => "播放指针", "en" => "Playhead" }) {
                        Shape(kind: rect, fill: accent)
                    }
                }
                PluginColor::Red => {
                    Canvas(at: app.progress, width: 2.5, height: 32, label: tr! { "zh-Hans" => "播放指针", "en" => "Playhead" }) {
                        Shape(kind: rect, fill: status.error)
                    }
                }
                PluginColor::Orange => {
                    Canvas(at: app.progress, width: 2.5, height: 32, label: tr! { "zh-Hans" => "播放指针", "en" => "Playhead" }) {
                        Shape(kind: rect, fill: status.warning)
                    }
                }
                PluginColor::Green => {
                    Canvas(at: app.progress, width: 2.5, height: 32, label: tr! { "zh-Hans" => "播放指针", "en" => "Playhead" }) {
                        Shape(kind: rect, fill: status.success)
                    }
                }
                PluginColor::White => {
                    Canvas(at: app.progress, width: 2.5, height: 32, label: tr! { "zh-Hans" => "播放指针", "en" => "Playhead" }) {
                        Shape(kind: rect, fill: text.primary)
                    }
                }
            }
        }
    }
}

/// Chapter pips along the top edge of the raised mpv-style timeline.
#[component]
pub fn player_mpv_chapter_ticks(app: erika::Client) -> impl View {
    ui! {
        if app.player.has_chapters && app.duration > 0.0 {
            Rail(axis: horizontal) {
                ForEach(items: app.player.chapters, key: id) |chapter| {
                    if chapter.at > 0.0 {
                        Canvas(at: chapter.at, width: 5, height: 5) {
                            Shape(kind: ellipse, fill: text.primary)
                        }
                    }
                }
            }
        }
    }
}

/// Raised mpv-style full-width bottom timeline: translucent dark track, thin
/// vertical playhead needle, top-edge chapter markers, elapsed / remaining time,
/// and direct click/drag seeking across the full strip.
#[component]
pub fn player_mpv_timeline(
    app: erika::Client,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Stack(height: 32) {
            if !draft.mpv_seek_active {
                Watch(value: app.progress) => draft.mpv_seek_value.set(app.progress)
            }
            Swipe(
                id: mpv_seek,
                label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" },
                value: draft.mpv_seek_value,
                min: 0,
                max: 1,
                axis: horizontal,
                track: true,
                continuous: true,
                active: draft.mpv_seek_active
            ) {
                Stack(height: 32, align: center) {
                    Canvas(height: 32) {
                        Shape(kind: rect, fill: surface.canvas, opacity: 0.86)
                        Shape(kind: rect, y: 0, height: 1, fill: text.primary, opacity: 0.14)
                    }
                    player_mpv_needle(app: app)
                    Column(gap: 0, height: 32) {
                        player_mpv_chapter_ticks(app: app)
                        Spacer
                    }
                    Row(padding_x: 12, height: 32, align: center) {
                        Stack(variant: player_text) { player_elapsed_text(app: app) }
                        Spacer
                        Stack(variant: player_secondary) { player_mpv_remaining_text(app: app) }
                    }
                }
            } => app.seek(draft.mpv_seek_value)
        }
    }
}

/// Centered Canvas speed-scale dial shown above the raised mpv-style timeline:
/// click or drag horizontally along the tick scale (or scroll wheel) to adjust
/// (`0.25×`–`4.0×`), and click the top speed label to reset to `1.0×`.
#[component]
pub fn player_mpv_rate_dial(
    app: erika::Client,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Stack(variant: mpv_rate_dial, width: 136, height: 40) {
            Canvas(width: 136, height: 40) {
                Shape(kind: rounded, corner: 6, fill: surface.canvas, opacity: 0.88, stroke: text.primary, stroke_width: 0.5)
            }
            if !draft.mpv_rate_active {
                Watch(value: app.player.rate) => draft.mpv_rate_drag.set(app.player.rate)
            }
            WheelUp => app.step_dial_rate(0.1)
            WheelDown => app.step_dial_rate(-0.1)
            Column(gap: 0, padding_x: 10, padding_y: 3, width: 136, height: 40, align: center) {
                Button(
                    id: mpv_rate_reset,
                    label: tr! { "zh-Hans" => "重置为 1.0 倍速", "en" => "Reset speed to 1.0×" },
                    variant: mpv_rate_reset
                ) {
                    Stack(variant: player_text) {
                        Text(content: app.player.rate_label, style: caption, lines: 1)
                    }
                } => app.reset_speed()
                Swipe(
                    id: mpv_rate_swipe,
                    label: tr! { "zh-Hans" => "调节播放速度", "en" => "Adjust playback speed" },
                    value: draft.mpv_rate_drag,
                    min: 0.25,
                    max: 4.0,
                    axis: horizontal,
                    track: true,
                    continuous: true,
                    active: draft.mpv_rate_active
                ) {
                    Stack(width: 116, height: 18, align: center) {
                        Stack(width: 116, height: 14, align: bottom) {
                            Canvas(width: 116, height: 14, label: tr! { "zh-Hans" => "倍速刻度", "en" => "Speed scale" }) {
                                Shape(kind: rect, x: 1, y: 2, width: 1, height: 9, fill: text.primary, opacity: 0.5)
                                Shape(kind: rect, x: 12.3, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 23.6, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 34.9, y: 3, width: 1, height: 8, fill: text.primary, opacity: 0.55)
                                Shape(kind: rect, x: 46.2, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 57.25, y: 1, width: 1.5, height: 10, fill: text.primary, opacity: 0.85)
                                Shape(kind: rect, x: 68.8, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 80.1, y: 3, width: 1, height: 8, fill: text.primary, opacity: 0.55)
                                Shape(kind: rect, x: 91.4, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 102.7, y: 4, width: 1, height: 6, fill: text.primary, opacity: 0.45)
                                Shape(kind: rect, x: 114, y: 2, width: 1, height: 9, fill: text.primary, opacity: 0.5)
                                Shape(kind: rounded, x: 53.5, y: 11, width: 9, height: 3, corner: 1.5, fill: text.primary, opacity: 0.95)
                            }
                            Rail(axis: horizontal) {
                                Canvas(at: app.player.rate_dial_position, width: 2.5, height: 12) {
                                    Shape(kind: rounded, corner: 1, fill: accent)
                                }
                            }
                        }
                    }
                } => app.set_dial_rate(draft.mpv_rate_drag)
            }
        }
    }
}

/// Bottom action row placed above the raised mpv-style timeline, with the
/// Canvas speed dial centered between left transport/danmaku and right utility tools.
#[component]
pub fn player_mpv_controls(
    app: erika::Client,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Row(gap: 12, align: center, height: 50) {
            Stack(variant: player_ambient) {
                Row(gap: 6, align: center, height: 44) {
                    IconButton(id: mpv_previous, variant: transport, icon: "backward.end.fill", label: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, height: 36, prominence: plain, enabled: app.player.has_previous) => app.change_episode(-1)
                    IconButton(id: mpv_rewind, icon: "gobackward.10", variant: transport, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }, height: 36, prominence: plain) => app.skip(-10.0)
                    if app.paused {
                        IconButton(id: mpv_play, icon: "play.fill", label: tr! { "zh-Hans" => "播放", "en" => "Play" }, variant: transport, height: 40, prominence: plain) => app.toggle_pause()
                    } else {
                        IconButton(id: mpv_pause, icon: "pause.fill", label: tr! { "zh-Hans" => "暂停", "en" => "Pause" }, variant: transport, height: 40, prominence: plain) => app.toggle_pause()
                    }
                    IconButton(id: mpv_forward, icon: "goforward.10", variant: transport, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }, height: 36, prominence: plain) => app.skip(10.0)
                    IconButton(id: mpv_next, variant: transport, icon: "forward.end.fill", label: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, height: 36, prominence: plain, enabled: app.player.has_next) => app.change_episode(1)
                }
            }
            if (build.modules.danmaku && app.features.danmaku) {
                Stack(variant: player_buttons_ambient) {
                    Stack(variant: player_buttons) {
                        ControlGroup(height: 36) {
                            PopoverButton(id: mpv_danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, icon: "text.bubble", presented: draft.danmaku_open) {
                                Stack(appearance: dark, tint: text.primary) { player_danmaku_quick(app: app) }
                            }
                            PopoverButton(id: mpv_compose_danmaku, label: tr! { "zh-Hans" => "发弹幕", "en" => "Send danmaku" }, icon: "paperplane", presented: draft.composer_open) {
                                Stack(appearance: dark, tint: text.primary) { player_danmaku_composer(app: app) }
                            }
                        }
                    }
                }
            }
            Spacer
            player_mpv_rate_dial(app: app)
            Spacer
            Stack(variant: player_buttons_ambient) {
                Stack(variant: player_buttons) {
                    ControlGroup(height: 36) {
                        player_subtitle_menu(app: app)
                        PopoverButton(id: mpv_rate, icon: "speedometer", label: tr! { "zh-Hans" => "播放速度", "en" => "Playback speed" }, presented: draft.rate_open) {
                            Stack(appearance: dark, tint: text.primary) { player_speed_menu(app: app) }
                        }
                        if (build.modules.enhance && app.features.enhance) {
                            PopoverButton(id: mpv_enhancement, icon: "sparkles", label: tr! { "zh-Hans" => "画质增强", "en" => "Enhancement" }, presented: draft.enhancement_open) {
                                Stack(appearance: dark, tint: text.primary) { player_enhancement_menu(app: app) }
                            }
                        }
                        if !window.short {
                            if window.fullscreen {
                                IconButton(id: mpv_exit_fullscreen, icon: "arrow.down.right.and.arrow.up.left", label: tr! { "zh-Hans" => "退出全屏", "en" => "Exit full screen" }) => windows.main.toggle_fullscreen()
                            } else {
                                IconButton(id: mpv_fullscreen, icon: "viewfinder", label: tr! { "zh-Hans" => "全屏", "en" => "Full screen" }) => windows.main.toggle_fullscreen()
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Leaf duration label isolated from 250 ms elapsed/progress ticks.
#[component]
pub fn player_duration_text(app: erika::Client) -> impl View {
    ui! {
        Text(content: tr! { "zh-Hans" => "{time, duration, mm:ss}", "en" => "{time, duration, mm:ss}"; time: app.duration }, style: caption2)
    }
}

/// Leaf chapter dot markers rendered on a `Rail` over the seek track so
/// 250 ms progress ticks do not re-evaluate `ForEach(chapters)`.
#[component]
pub fn player_chapter_ticks(app: erika::Client) -> impl View {
    ui! {
        if app.player.has_chapters && app.duration > 0.0 {
            Rail {
                ForEach(items: app.player.chapters, key: id) |chapter| {
                    if chapter.at > 0.0 {
                        Canvas(at: chapter.at, width: 6, height: 6) { Shape(kind: ellipse, fill: status.error) }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_desktop_timeline(app: erika::Client) -> impl View {
    ui! {
        Stack(variant: player_ambient) {
            Stack(variant: player_overlay) {
                Row(gap: 10, align: center) {
                    Stack(variant: player_text, width: 44, align: trailing) {
                        player_elapsed_text(app: app)
                    }
                    Stack(align: center) {
                        Slider(id: position, appearance: dark, tint: text.primary, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }, label_hidden: true, current: app.progress, min: 0, max: 1) => app.seek(app.progress)
                        player_chapter_ticks(app: app)
                    }
                    Stack(variant: player_secondary, width: 44, align: leading) {
                        player_duration_text(app: app)
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_timeline(app: erika::Client, width: f64, end: f64) -> impl View {
    ui! {
        Stack(variant: player_ambient, align: top_leading) {
            Stack(variant: player_overlay, align: top_leading) {
                Positioned(x: 0, y: 0, width: width, height: 44) {
                    Slider(id: position, appearance: dark, tint: text.primary, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }, label_hidden: true, current: app.progress, min: 0, max: 1) => app.seek(app.progress)
                }
                if app.player.has_chapters && app.duration > 0.0 {
                    Positioned(x: 0, y: 19, width: width, height: 6) {
                        player_chapter_ticks(app: app)
                    }
                }
                Positioned(x: -68, y: 14, width: 54, height: 16) { Row { Spacer Stack(variant: player_text) { player_elapsed_text(app: app) } } }
                Positioned(x: end, y: 14, width: 54, height: 16) { Stack(variant: player_secondary) { player_duration_text(app: app) } }
            }
        }
    }
}

/// Transport, danmaku composer and utility controls share the timeline's outer edges.
#[component]
pub fn player_controls(
    app: erika::Client,
    windows: AppWindows,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Row(gap: 18, align: center, height: 64) {
            Stack(variant: player_ambient) {
                Row(gap: 10, align: center, height: 64) {
                    IconButton(id: previous, variant: transport, icon: "backward.end.fill", label: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, height: 44, prominence: plain, enabled: app.player.has_previous) => app.change_episode(-1)
                    IconButton(id: rewind, icon: "gobackward.10", variant: transport, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }, height: 44, prominence: plain, shortcut: app.keys.seek_back) => app.skip(-10.0)
                    if app.paused {
                        IconButton(id: play, icon: "play.fill", label: tr! { "zh-Hans" => "播放", "en" => "Play" }, variant: player_primary, height: 64, prominence: plain, shortcut: app.keys.play_pause) => app.toggle_pause()
                    } else {
                        IconButton(id: pause, icon: "pause.fill", label: tr! { "zh-Hans" => "暂停", "en" => "Pause" }, variant: player_primary, height: 64, prominence: plain, shortcut: app.keys.play_pause) => app.toggle_pause()
                    }
                    IconButton(id: forward, icon: "goforward.10", variant: transport, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }, height: 44, prominence: plain, shortcut: app.keys.seek_forward) => app.skip(10.0)
                    IconButton(id: next, variant: transport, icon: "forward.end.fill", label: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, height: 44, prominence: plain, enabled: app.player.has_next) => app.change_episode(1)
                }
            }
            if (build.modules.danmaku && app.features.danmaku) {
                Stack(variant: player_buttons_ambient) {
                    Stack(variant: player_buttons) {
                        ControlGroup(height: 40) {
                            PopoverButton(id: danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, icon: "text.bubble", presented: draft.danmaku_open) {
                                Stack(appearance: dark, tint: text.primary) { player_danmaku_quick(app: app) }
                            }
                            PopoverButton(id: compose_danmaku, label: tr! { "zh-Hans" => "发弹幕", "en" => "Send danmaku" }, icon: "paperplane", presented: draft.composer_open) {
                                Stack(appearance: dark, tint: text.primary) { player_danmaku_composer(app: app) }
                            }
                        }
                    }
                }
                Shortcut(key: app.keys.toggle_danmaku) => app.set_preference("show_danmaku", !app.preferences.show_danmaku)
            }
            Spacer
            Stack(variant: player_buttons_ambient) {
                Stack(variant: player_buttons) {
                    ControlGroup(height: 40) {
                        player_subtitle_menu(app: app)
                        PopoverButton(id: rate, icon: "speedometer", label: tr! { "zh-Hans" => "播放速度", "en" => "Playback speed" }, presented: draft.rate_open) {
                            Stack(appearance: dark, tint: text.primary) { player_speed_menu(app: app) }
                        }
                        if (build.modules.enhance && app.features.enhance) {
                            PopoverButton(id: enhancement, icon: "sparkles", label: tr! { "zh-Hans" => "画质增强", "en" => "Enhancement" }, presented: draft.enhancement_open) {
                                Stack(appearance: dark, tint: text.primary) { player_enhancement_menu(app: app) }
                            }
                        }
                        if !window.short {
                        if window.fullscreen {
                            IconButton(id: exit_fullscreen, icon: "arrow.down.right.and.arrow.up.left", label: tr! { "zh-Hans" => "退出全屏", "en" => "Exit full screen" }, shortcut: app.keys.fullscreen) => windows.main.toggle_fullscreen()
                        } else {
                            IconButton(id: fullscreen, icon: "viewfinder", label: tr! { "zh-Hans" => "全屏", "en" => "Full screen" }, shortcut: app.keys.fullscreen) => windows.main.toggle_fullscreen()
                        }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_enhancement_subpage_header(
    app: erika::Client,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        Row(gap: 6, align: center) {
            IconButton(id: enhancement_back, icon: "chevron.left", label: tr! { "zh-Hans" => "返回", "en" => "Back" }, prominence: plain) => draft.enhancement_page.set("")
            ForEach(items: app.player.enhancement_groups, key: id) |group| {
                if group.page_key == draft.enhancement_page {
                    Text(content: group.name, style: headline, lines: 1)
                }
            }
            ForEach(items: app.player.filter_groups, key: id) |group| {
                if group.page_key == draft.enhancement_page {
                    Text(content: group.name, style: headline, lines: 1)
                }
            }
            Spacer
        }
    }
}

#[component]
pub fn player_enhancement_content(
    app: erika::Client,
    show_telemetry: bool,
    #[session] draft: PlayerDraft,
) -> impl View {
    ui! {
        if draft.enhancement_page == "" {
            Column(gap: 14, appear: settings_page_in) {
                if app.player.enhancement_status.building || app.player.filter_status.building {
                    Row(gap: 8, padding_x: 4, align: center) {
                        Progress(label: tr! { "zh-Hans" => "正在准备着色器", "en" => "Preparing shaders" })
                        Stack(variant: panel_secondary) {
                            Text(content: tr! { "zh-Hans" => "正在准备着色器…", "en" => "Preparing shaders…" }, style: caption, lines: 1)
                        }
                        Spacer
                    }
                } else if app.player.enhancement_status.inactive && app.player.enhancement_status.reason != "" {
                    Row(padding_x: 4) {
                        Stack(variant: panel_secondary) {
                            Text(content: app.player.enhancement_status.reason, style: caption, lines: 2)
                        }
                        Spacer
                    }
                }
                if !app.player.filter_status.building && app.player.filter_status.inactive && app.player.filter_status.reason != "" {
                    Row(padding_x: 4) {
                        Stack(variant: panel_secondary) {
                            Text(content: app.player.filter_status.reason, style: caption, lines: 2)
                        }
                        Spacer
                    }
                }
                Column(gap: 6) {
                    Stack(variant: panel_secondary) {
                        Row(gap: 8, padding_x: 4, align: center) {
                            Text(content: tr! { "zh-Hans" => "超分辨率", "en" => "Upscaling" }, style: caption)
                            Spacer
                            if show_telemetry && app.player.enhancement_status.active && app.player.enhancement_status.telemetry != "" {
                                Text(content: app.player.enhancement_status.telemetry, style: caption, lines: 1)
                            }
                        }
                    }
                    Stack(variant: row_group) {
                        Column(gap: 2, padding: 4) {
                            Button(id: enhancement_off, label: tr! { "zh-Hans" => "关闭", "en" => "Off" }, variant: row) {
                                Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                    Text(content: tr! { "zh-Hans" => "关闭", "en" => "Off" }) Spacer
                                    if app.player.enhancement == "off" {
                                        Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                    }
                                }
                            } => app.set_enhancement("off")
                            ForEach(items: app.player.enhancement_groups, key: id) |group| {
                                if group.direct_id != "" {
                                    Button(id: enhancement_direct, label: group.name, variant: row) {
                                        Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                            Text(content: group.name, lines: 1) Spacer
                                            if group.selected {
                                                Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                            }
                                        }
                                    } => app.set_enhancement(group.direct_id)
                                } else {
                                    Button(id: enhancement_group, label: group.name, variant: row) {
                                        Row(gap: 8, height: 32, padding_x: 4, align: center) {
                                            Text(content: group.name, lines: 1) Spacer
                                            if group.selected {
                                                Stack(variant: panel_secondary) { Text(content: group.selected_name, style: caption, lines: 1) }
                                            }
                                            Stack(variant: panel_secondary) { Label(title: tr! { "zh-Hans" => "展开", "en" => "Open" }, icon: "chevron.right", display: icon, style: caption) }
                                        }
                                    } => draft.enhancement_page.set(group.page_key)
                                }
                            }
                        }
                    }
                }
                if app.player.filter_supports_custom && app.player.has_filters {
                    Column(gap: 6) {
                        Stack(variant: panel_secondary) {
                            Row(gap: 8, padding_x: 4, align: center) {
                                Text(content: tr! { "zh-Hans" => "画面滤镜", "en" => "Picture filter" }, style: caption)
                                Spacer
                                if show_telemetry && app.player.filter_status.active && app.player.filter_status.telemetry != "" {
                                    Text(content: app.player.filter_status.telemetry, style: caption, lines: 1)
                                }
                            }
                        }
                        Stack(variant: row_group) {
                            Column(gap: 2, padding: 4) {
                                Button(id: filter_off, label: tr! { "zh-Hans" => "关闭", "en" => "Off" }, variant: row) {
                                    Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                        Text(content: tr! { "zh-Hans" => "关闭", "en" => "Off" }) Spacer
                                        if app.player.filter == "off" {
                                            Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                        }
                                    }
                                } => app.set_filter("off")
                                ForEach(items: app.player.filter_groups, key: id) |group| {
                                    if group.direct_id != "" {
                                        Button(id: filter_direct, label: group.name, variant: row) {
                                            Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                                Text(content: group.name, lines: 1) Spacer
                                                if group.selected {
                                                    Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                                }
                                            }
                                        } => app.set_filter(group.direct_id)
                                    } else {
                                        Button(id: filter_group, label: group.name, variant: row) {
                                            Row(gap: 8, height: 32, padding_x: 4, align: center) {
                                                Text(content: group.name, lines: 1) Spacer
                                                if group.selected {
                                                    Stack(variant: panel_secondary) { Text(content: group.selected_name, style: caption, lines: 1) }
                                                }
                                                Stack(variant: panel_secondary) { Label(title: tr! { "zh-Hans" => "展开", "en" => "Open" }, icon: "chevron.right", display: icon, style: caption) }
                                            }
                                        } => draft.enhancement_page.set(group.page_key)
                                    }
                                }
                            }
                        }
                    }
                }
                if app.features.plugins && (app.player.enhancement_supports_custom || app.player.filter_supports_custom) {
                    Stack(variant: row_group) {
                        Column(gap: 2, padding: 4) {
                            Button(id: enhancement_plugins, label: tr! { "zh-Hans" => "模型与滤镜插件", "en" => "Model and filter plugins" }, variant: row) {
                                Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                    Label(title: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, icon: "puzzlepiece.extension", display: icon)
                                    Text(content: tr! { "zh-Hans" => "模型与滤镜插件", "en" => "Model and filter plugins" }, lines: 1)
                                    Spacer
                                    Stack(variant: panel_secondary) { Label(title: tr! { "zh-Hans" => "打开", "en" => "Open" }, icon: "chevron.right", display: icon, style: caption) }
                                }
                            } => app.open_picture_plugins()
                        }
                    }
                }
            }
        } else {
            Column(gap: 6, appear: settings_page_in) {
                Stack(variant: row_group) {
                    Column(gap: 2, padding: 4) {
                        ForEach(items: app.player.enhancements, key: id) |item| {
                            if item.page_key == draft.enhancement_page {
                                Button(id: enhancement_item, label: item.name, variant: row) {
                                    Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                        Text(content: item.name, lines: 1) Spacer
                                        if app.player.enhancement == item.id {
                                            Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                        }
                                    }
                                } => app.set_enhancement(item.id)
                            }
                        }
                        ForEach(items: app.player.filters, key: id) |item| {
                            if item.page_key == draft.enhancement_page {
                                Button(id: filter_item, label: item.name, variant: row) {
                                    Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                        Text(content: item.name, lines: 1) Spacer
                                        if app.player.filter == item.id {
                                            Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                        }
                                    }
                                } => app.set_filter(item.id)
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_enhancement_menu(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Column(gap: 12, width: 320, padding: 6) {
            if draft.enhancement_page == "" {
                Text(content: tr! { "zh-Hans" => "画质增强", "en" => "Enhancement" }, style: title3)
            } else {
                player_enhancement_subpage_header(app: app)
            }
            Stack(height: if window.short || window.compact || window.medium { 180 } else { 340 }) {
                ScrollView {
                    player_enhancement_content(app: app, show_telemetry: false)
                }
            }
        }
    }
}

/// Sending a comment: the text, its color, and the button. The desktop's
/// danmaku controls and the phone's left rail open it.
#[component]
pub fn player_danmaku_composer(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Column(gap: 14, width: 320, padding: 10) {
            Text(content: tr! { "zh-Hans" => "发弹幕", "en" => "Send danmaku" }, style: title3)
            FocusRegion {
                Column(gap: 12) {
                    Stack(enabled: !app.player.sending_danmaku) {
                        TextInput(id: danmaku_text, label: tr! { "zh-Hans" => "弹幕内容", "en" => "Danmaku message" }, label_hidden: true, prompt: tr! { "zh-Hans" => "发个友善的弹幕…", "en" => "Say something kind…" }, value: draft.text, clear_key: app.player.danmaku_sent_revision) => app.send_danmaku(draft.text)
                    }
                    player_danmaku_colors(app: app)
                    Row {
                        Spacer
                        Button(id: send, icon: "paperplane", label: tr! { "zh-Hans" => "发送", "en" => "Send" }, shape: capsule, height: 32, prominence: prominent, enabled: !app.player.sending_danmaku) => app.send_danmaku(draft.text)
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_speed_menu(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 12, width: 224, padding: 4) {
            Text(content: tr! { "zh-Hans" => "播放速度", "en" => "Playback speed" }, style: title3)
            Stack(variant: row_group) {
                Column(gap: 2, padding: 4) {
                    ForEach(items: app.speeds, key: id) |speed| {
                        Button(id: rate_option, label: speed.label, variant: row) {
                            Row(gap: 10, height: 30, padding_x: 4, align: center) {
                                Text(content: speed.label) Spacer
                                if speed.selected {
                                    Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) }
                                }
                            }
                        } => app.set_rate(speed.rate)
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_danmaku_quick(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 14, padding: 10, width: 320) {
            Switch(id: show_danmaku, label: tr! { "zh-Hans" => "显示弹幕", "en" => "Show danmaku" }, checked: app.preferences.show_danmaku) => app.set_preference("show_danmaku", app.preferences.show_danmaku)
            Column(gap: 4) {
                Row(align: center) {
                    Text(content: tr! { "zh-Hans" => "不透明度", "en" => "Opacity" }) Spacer
                    Text(content: tr! { "zh-Hans" => "{value}%", "en" => "{value}%"; value: app.danmaku_settings.opacity_percent })
                }
                Slider(id: opacity, label: tr! { "zh-Hans" => "不透明度", "en" => "Opacity" }, label_hidden: true, current: app.danmaku_settings.opacity, continuous: true, min: 0, max: 1) => app.set_danmaku_number("opacity", app.danmaku_settings.opacity)
            }
            Column(gap: 4) {
                Row(align: center) {
                    Text(content: tr! { "zh-Hans" => "字号", "en" => "Font size" }) Spacer
                    Text(content: tr! { "zh-Hans" => "{value} pt", "en" => "{value} pt"; value: app.danmaku_settings.font_points })
                }
                Slider(id: font_size, label: tr! { "zh-Hans" => "字号", "en" => "Font size" }, label_hidden: true, current: app.danmaku_settings.font_size, continuous: true, min: 0, max: 1) => app.set_danmaku_number("font_size", app.danmaku_settings.font_size)
            }
            Picker(id: area, label: tr! { "zh-Hans" => "显示区域", "en" => "Display area" }, selected: app.preferences.danmaku_area, style: segmented) => app.set_danmaku_area(app.preferences.danmaku_area)
            Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "屏蔽", "en" => "Block" }, style: caption) }
            Row(gap: 8) {
                Switch(id: top, label: tr! { "zh-Hans" => "顶部", "en" => "Top" }, checked: app.danmaku_settings.block_top, style: button, shape: capsule, height: 30) => app.set_danmaku_switch("block_top", app.danmaku_settings.block_top)
                Switch(id: bottom, label: tr! { "zh-Hans" => "底部", "en" => "Bottom" }, checked: app.danmaku_settings.block_bottom, style: button, shape: capsule, height: 30) => app.set_danmaku_switch("block_bottom", app.danmaku_settings.block_bottom)
                Switch(id: scroll, label: tr! { "zh-Hans" => "滚动", "en" => "Scrolling" }, checked: app.danmaku_settings.block_scroll, style: button, shape: capsule, height: 30) => app.set_danmaku_switch("block_scroll", app.danmaku_settings.block_scroll)
            }
            // Five-second steps here; exact offsets in the danmaku settings.
            Column(gap: 6) {
                Row(align: center) {
                    Text(content: tr! { "zh-Hans" => "弹幕偏移", "en" => "Danmaku delay" }) Spacer
                    player_danmaku_offset(app: app)
                }
                Row(gap: 8) {
                    Button(id: danmaku_earlier, label: tr! { "zh-Hans" => "提前 5 秒", "en" => "5 s earlier" }, shape: capsule, height: 30) => app.shift_danmaku_offset(-5.0)
                    Button(id: danmaku_offset_reset, label: tr! { "zh-Hans" => "恢复", "en" => "Reset" }, shape: capsule, height: 30, enabled: app.danmaku_settings.delay < -0.05 || app.danmaku_settings.delay > 0.05) => app.set_danmaku_offset(0.0)
                    Button(id: danmaku_later, label: tr! { "zh-Hans" => "延后 5 秒", "en" => "5 s later" }, shape: capsule, height: 30) => app.shift_danmaku_offset(5.0)
                }
            }
            Button(id: more, label: tr! { "zh-Hans" => "更多弹幕设置…", "en" => "More danmaku settings…" }, prominence: plain) => app.player_tab(PlayerTab::Danmaku)
        }
    }
}

/// Settings registered by plugins belong to playback settings, not the
/// compact danmaku quick controls.
#[component]
pub fn player_plugin_settings(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 14, padding_x: 4, padding_y: 8) {
            ForEach(items: app.player.plugin_menu, key: key) |row| {
                if row.kind == PluginEntryKind::Color {
                    Column(gap: 6) {
                        Text(content: row.title)
                        Picker(id: plugin_menu_color, label: row.title, label_hidden: true, selected: row.color, style: segmented) => app.set_plugin_menu_color(row.plugin, row.id, row.color)
                    }
                } else {
                    Switch(id: plugin_menu_switch, label: row.title, checked: row.on) => app.set_plugin_menu_switch(row.plugin, row.id, row.on)
                }
            }
        }
    }
}

/// Leaf danmaku density band, isolated from the 250 ms progress strip updates.
#[component]
pub fn player_danmaku_density_overlay(app: erika::Client) -> impl View {
    ui! {
        if app.player.danmaku_density_shown {
            match app.player.danmaku_density_color {
                PluginColor::Accent => {
                    Canvas(height: 20, label: tr! { "zh-Hans" => "弹幕密度", "en" => "Danmaku density" }) {
                        Series(values: app.player.danmaku_density, kind: area, fill: accent, opacity: 0.35)
                        Series(values: app.player.danmaku_density, kind: line, stroke: accent, stroke_width: 1.5, opacity: 0.9)
                    }
                }
                PluginColor::Red => {
                    Canvas(height: 20, label: tr! { "zh-Hans" => "弹幕密度", "en" => "Danmaku density" }) {
                        Series(values: app.player.danmaku_density, kind: area, fill: status.error, opacity: 0.35)
                        Series(values: app.player.danmaku_density, kind: line, stroke: status.error, stroke_width: 1.5, opacity: 0.9)
                    }
                }
                PluginColor::Orange => {
                    Canvas(height: 20, label: tr! { "zh-Hans" => "弹幕密度", "en" => "Danmaku density" }) {
                        Series(values: app.player.danmaku_density, kind: area, fill: status.warning, opacity: 0.35)
                        Series(values: app.player.danmaku_density, kind: line, stroke: status.warning, stroke_width: 1.5, opacity: 0.9)
                    }
                }
                PluginColor::Green => {
                    Canvas(height: 20, label: tr! { "zh-Hans" => "弹幕密度", "en" => "Danmaku density" }) {
                        Series(values: app.player.danmaku_density, kind: area, fill: status.success, opacity: 0.35)
                        Series(values: app.player.danmaku_density, kind: line, stroke: status.success, stroke_width: 1.5, opacity: 0.9)
                    }
                }
                PluginColor::White => {
                    Canvas(height: 20, label: tr! { "zh-Hans" => "弹幕密度", "en" => "Danmaku density" }) {
                        Series(values: app.player.danmaku_density, kind: area, fill: text.primary, opacity: 0.35)
                        Series(values: app.player.danmaku_density, kind: line, stroke: text.primary, stroke_width: 1.5, opacity: 0.9)
                    }
                }
            }
        }
    }
}

/// Leaf progress strip band, updated every 250 ms while playing.
#[component]
pub fn player_progress_strip_overlay(app: erika::Client) -> impl View {
    ui! {
        if app.player.progress_strip_shown {
            match app.player.progress_strip_color {
                PluginColor::Accent => {
                    Canvas(height: 2, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }) { Series(values: app.player.progress_strip, kind: area, max: 1, fill: accent) }
                }
                PluginColor::Red => {
                    Canvas(height: 2, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }) { Series(values: app.player.progress_strip, kind: area, max: 1, fill: status.error) }
                }
                PluginColor::Orange => {
                    Canvas(height: 2, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }) { Series(values: app.player.progress_strip, kind: area, max: 1, fill: status.warning) }
                }
                PluginColor::Green => {
                    Canvas(height: 2, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }) { Series(values: app.player.progress_strip, kind: area, max: 1, fill: status.success) }
                }
                PluginColor::White => {
                    Canvas(height: 2, label: tr! { "zh-Hans" => "播放进度", "en" => "Playback position" }) { Series(values: app.player.progress_strip, kind: area, max: 1, fill: text.primary) }
                }
            }
        }
    }
}

/// What plugins draw along the bottom of the picture: the danmaku density
/// chart above a separate progress line. Each keeps its own height and
/// theme color, whether the other plugin is on or off.
#[component]
pub fn player_plugin_overlays(app: erika::Client) -> impl View {
    ui! {
        // These are adjacent drawing bands, not overlapping layers. The
        // spacer also anchors them to the physical bottom when bleed adds
        // letterbox room beyond the design scene.
        Column(gap: 0) {
            Spacer
            player_danmaku_density_overlay(app: app)
            player_progress_strip_overlay(app: app)
        }
    }
}

/// The danmaku offset as the viewer reads it: earlier, later or none.
#[component]
pub fn player_danmaku_offset(app: erika::Client) -> impl View {
    ui! {
        if app.danmaku_settings.delay < -0.05 {
            Text(content: tr! { "zh-Hans" => "提前 {value} 秒", "en" => "Advance {value} s"; value: app.danmaku_settings.delay_seconds })
        } else if app.danmaku_settings.delay > 0.05 {
            Text(content: tr! { "zh-Hans" => "延后 {value} 秒", "en" => "Delay {value} s"; value: app.danmaku_settings.delay_seconds })
        } else {
            Text(content: tr! { "zh-Hans" => "0.0 秒", "en" => "0.0 s" })
        }
    }
}

/// The composer's colors, one chip each with the chosen one selected, and
/// the hexadecimal field once a plugin turns it on. Only the color is chosen;
/// the comment shows in it when sent.
#[component]
pub fn player_danmaku_colors(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Column(gap: 8) {
            Flow(gap: 6) {
                ForEach(items: app.player.danmaku_colors, key: rgb) |color| {
                    Switch(id: danmaku_color, label: color.label, checked: app.player.danmaku_color == color.rgb, style: button, shape: capsule, height: 30) => app.set_danmaku_color(color.rgb)
                }
            }
            if app.player.danmaku_hex_input {
                TextInput(id: danmaku_color_hex, label: tr! { "zh-Hans" => "十六进制颜色", "en" => "Hex color" }, label_hidden: true, prompt: tr! { "zh-Hans" => "#RRGGBB，回车确定", "en" => "#RRGGBB, then Return" }, value: draft.color_hex) => app.set_danmaku_color_hex(draft.color_hex)
            }
        }
    }
}

#[component]
pub fn player_panel_tabs(app: erika::Client) -> impl View {
    ui! {
        // `.c-seg`: 34 points tall, whatever the platform's control.
        Row(height: 34, align: center) {
            // The picture page holds the enhance module's upscaling
            // alone, the danmaku page the danmaku module's, and the
            // playlist page only appears when there are multiple items.
            if app.player.episodes {
                if (build.modules.danmaku && app.features.danmaku) && (build.modules.enhance && app.features.enhance) {
                    Picker(id: tab_with_playlist, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                        PickerOption(value: PlayerTab::Danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })
                        PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                        PickerOption(value: PlayerTab::Picture, label: tr! { "zh-Hans" => "画面", "en" => "Picture" })
                        PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                        PickerOption(value: PlayerTab::Playlist, label: tr! { "zh-Hans" => "列表", "en" => "Queue" })
                        PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                    } => app.player_tab(app.player.tab)
                } else if (build.modules.danmaku && app.features.danmaku) {
                    Picker(id: tab_with_playlist_without_picture, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                        PickerOption(value: PlayerTab::Danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })
                        PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                        PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                        PickerOption(value: PlayerTab::Playlist, label: tr! { "zh-Hans" => "列表", "en" => "Queue" })
                        PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                    } => app.player_tab(app.player.tab)
                } else if (build.modules.enhance && app.features.enhance) {
                    Picker(id: tab_with_playlist_without_danmaku, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                        PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                        PickerOption(value: PlayerTab::Picture, label: tr! { "zh-Hans" => "画面", "en" => "Picture" })
                        PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                        PickerOption(value: PlayerTab::Playlist, label: tr! { "zh-Hans" => "列表", "en" => "Queue" })
                        PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                    } => app.player_tab(app.player.tab)
                } else {
                    Picker(id: tab_with_playlist_plain, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                        PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                        PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                        PickerOption(value: PlayerTab::Playlist, label: tr! { "zh-Hans" => "列表", "en" => "Queue" })
                        PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                    } => app.player_tab(app.player.tab)
                }
            } else if (build.modules.danmaku && app.features.danmaku) && (build.modules.enhance && app.features.enhance) {
                Picker(id: tab, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                    PickerOption(value: PlayerTab::Danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })
                    PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                    PickerOption(value: PlayerTab::Picture, label: tr! { "zh-Hans" => "画面", "en" => "Picture" })
                    PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                    PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                } => app.player_tab(app.player.tab)
            } else if (build.modules.danmaku && app.features.danmaku) {
                Picker(id: tab_without_picture, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                    PickerOption(value: PlayerTab::Danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })
                    PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                    PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                    PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                } => app.player_tab(app.player.tab)
            } else if (build.modules.enhance && app.features.enhance) {
                Picker(id: tab_without_danmaku, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                    PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                    PickerOption(value: PlayerTab::Picture, label: tr! { "zh-Hans" => "画面", "en" => "Picture" })
                    PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                    PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                } => app.player_tab(app.player.tab)
            } else {
                Picker(id: tab_plain, label: tr! { "zh-Hans" => "播放设置分页", "en" => "Playback settings tab" }, label_hidden: true, selected: app.player.tab, style: segmented) {
                    PickerOption(value: PlayerTab::Subtitles, label: tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })
                    PickerOption(value: PlayerTab::Audio, label: tr! { "zh-Hans" => "音频", "en" => "Audio" })
                    PickerOption(value: PlayerTab::Playback, label: tr! { "zh-Hans" => "播放", "en" => "Playback" })
                } => app.player_tab(app.player.tab)
            }
        }
    }
}

#[component]
pub fn player_panel(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Column(gap: 0, width: if window.short || window.compact || window.medium { 340 } else { 360 }) {
            // Keep navigation visible while long track lists scroll.
            Text(content: tr! { "zh-Hans" => "播放设置", "en" => "Playback settings" }, style: title3)
            Canvas(height: 12)
            player_panel_tabs(app: app)
            Canvas(height: 4)
            Stack(height: if window.short || window.compact || window.medium { 180 } else { 360 }) {
                ScrollView {
                    match app.player.tab {
                        PlayerTab::Danmaku => { Column(gap: 0, appear: settings_page_in) {
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "显示", "en" => "Display" }, style: caption) } Spacer }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "显示弹幕", "en" => "Show danmaku" }) Spacer Switch(id: show_danmaku, label: tr! { "zh-Hans" => "显示弹幕", "en" => "Show danmaku" }, label_hidden: true, style: switch, checked: app.preferences.show_danmaku) => app.set_preference("show_danmaku", app.preferences.show_danmaku) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "高清弹幕", "en" => "High-resolution danmaku" }) Spacer Switch(id: danmaku_supersampling, label: tr! { "zh-Hans" => "高清弹幕", "en" => "High-resolution danmaku" }, label_hidden: true, style: switch, checked: app.danmaku_settings.supersampling) => app.set_danmaku_switch("supersampling", app.danmaku_settings.supersampling) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Column(gap: 4, padding_x: 4, padding_y: 8) {
                                    Row(align: center) {
                                        Text(content: tr! { "zh-Hans" => "速度", "en" => "Speed" }) Spacer
                                        Text(content: tr! { "zh-Hans" => "{value} 秒/屏", "en" => "{value} s/screen"; value: app.danmaku_settings.scroll_seconds })
                                    }
                                    Slider(id: speed, label: tr! { "zh-Hans" => "速度", "en" => "Speed" }, label_hidden: true, current: app.danmaku_settings.speed, continuous: true, min: 0, max: 1) => app.set_danmaku_number("speed", app.danmaku_settings.speed)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "合并重复弹幕", "en" => "Merge duplicates" }) Spacer Switch(id: merge, label: tr! { "zh-Hans" => "合并重复弹幕", "en" => "Merge duplicates" }, label_hidden: true, style: switch, checked: app.danmaku_settings.merge) => app.set_danmaku_switch("merge", app.danmaku_settings.merge) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "随机染色", "en" => "Random colors" }) Spacer Switch(id: random_colors, label: tr! { "zh-Hans" => "随机染色", "en" => "Random colors" }, label_hidden: true, style: switch, checked: app.danmaku_settings.random_colors) => app.set_danmaku_switch("random_colors", app.danmaku_settings.random_colors) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) {
                                    Text(content: tr! { "zh-Hans" => "阴影样式", "en" => "Shadow style" })
                                    Spacer
                                    Picker(id: panel_danmaku_shadow, label: tr! { "zh-Hans" => "阴影样式", "en" => "Shadow style" }, label_hidden: true, selected: app.danmaku_settings.shadow_style) => app.set_danmaku_shadow_style(app.danmaku_settings.shadow_style)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, padding_x: 4, padding_y: 8, align: center) {
                                    Text(content: tr! { "zh-Hans" => "描边宽度", "en" => "Outline width" })
                                    Spacer
                                    NumberInput(id: panel_danmaku_outline, label: tr! { "zh-Hans" => "描边宽度", "en" => "Outline width" }, label_hidden: true, current: app.danmaku_settings.outline_width, min: 0, max: 6, step: 0.5, precision: 1) => app.set_danmaku_number("outline_width", app.danmaku_settings.outline_width)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Column(gap: 4, padding_x: 4, padding_y: 8) {
                                    Row(align: center) {
                                        Text(content: tr! { "zh-Hans" => "弹幕偏移", "en" => "Danmaku delay" }) Spacer
                                        player_danmaku_offset(app: app)
                                    }
                                    Slider(id: danmaku_delay, label: tr! { "zh-Hans" => "弹幕偏移", "en" => "Danmaku delay" }, label_hidden: true, current: app.danmaku_settings.delay, continuous: true, min: -10, max: 10) => app.set_danmaku_number("delay", app.danmaku_settings.delay)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 6, padding_x: 4, padding_y: 8, align: center) {
                                    TextInput(id: panel_block_word, label: tr! { "zh-Hans" => "屏蔽词", "en" => "Block word" }, label_hidden: true, value: draft.quick_block_word, prompt: tr! { "zh-Hans" => "添加屏蔽词", "en" => "Add block word" }, submit: clear) => app.add_danmaku_block_word(draft.quick_block_word)
                                    Button(id: panel_block_word_add, label: tr! { "zh-Hans" => "添加", "en" => "Add" }, shape: capsule, height: 28, clears: draft.quick_block_word) => app.add_danmaku_block_word(draft.quick_block_word)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "来源", "en" => "Sources" }, style: caption) } Spacer }
                                if app.player.has_danmaku_tracks {
                                    ForEach(items: app.player.danmaku_tracks, key: id) |track| {
                                        Column(gap: 6, padding_x: 4, padding_y: 8) {
                                            Row(gap: 8, align: center) {
                                                Column(gap: 1) {
                                                    Text(content: track.name, lines: 1)
                                                    Stack(variant: panel_secondary) {
                                                        Text(content: tr! { "zh-Hans" => "{count} 条", "en" => "{count}"; count: track.count }, style: caption)
                                                    }
                                                }
                                                Spacer
                                                Switch(id: danmaku_track_enabled, label: track.name, label_hidden: true, style: switch, checked: track.enabled) => app.set_danmaku_track_enabled(track.id, track.enabled)
                                                IconButton(id: remove_danmaku_track, icon: "trash", label: tr! { "zh-Hans" => "移除", "en" => "Remove" }, prominence: plain) => app.remove_danmaku_track(track.id)
                                            }
                                            Row(gap: 6, align: center) {
                                                Button(id: danmaku_track_earlier, label: tr! { "zh-Hans" => "-0.5s", "en" => "-0.5s" }, shape: capsule, height: 26) => app.shift_danmaku_track_offset(track.id, -0.5)
                                                Stack(variant: panel_secondary) { Text(content: track.offset_text, style: caption) }
                                                Button(id: danmaku_track_later, label: tr! { "zh-Hans" => "+0.5s", "en" => "+0.5s" }, shape: capsule, height: 26) => app.shift_danmaku_track_offset(track.id, 0.5)
                                                Spacer
                                            }
                                        }
                                        Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                    }
                                } else if app.player.danmaku_count > 0 {
                                    Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: app.player.danmaku_source, lines: 1) Spacer Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "{count} 条", "en" => "{count}"; count: app.player.danmaku_count }, style: body) } }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                } else {
                                    Row(gap: 12, height: 46, padding_x: 4, align: center) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "没有弹幕", "en" => "No danmaku" }) } Spacer }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                // A television has no files to mount.
                                if !window.tv { Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "挂载本地弹幕", "en" => "Local danmaku" }) Spacer Button(id: local_danmaku, label: tr! { "zh-Hans" => "xml / json", "en" => "xml / json" }, prominence: plain, pick: draft.danmaku_file, files: ".xml .json") => app.mount_danmaku(draft.danmaku_file) } }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                            } }
                        PlayerTab::Subtitles => { Column(gap: 0, appear: settings_page_in) {
                                Watch(value: app.player.subtitle_style.font_family) => draft.subtitle_font_family.set(app.player.subtitle_style.font_family)
                                if app.player.subtitle_now != "" {
                                    Column(gap: 0, padding_x: 4, padding_y: 6) {
                                        Stack(variant: document_block, align: leading) {
                                            Row(padding: 8) {
                                                Text(content: app.player.subtitle_now, style: caption, lines: 3)
                                                Spacer
                                            }
                                        }
                                    }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "延迟", "en" => "Timing" }, style: caption) } Spacer }
                                Row(gap: 6, height: 44, padding_x: 4, align: center) {
                                    Text(content: tr! { "zh-Hans" => "字幕延迟", "en" => "Delay" })
                                    Spacer
                                    Button(id: subtitle_delay_earlier, label: tr! { "zh-Hans" => "-0.5s", "en" => "-0.5s" }, shape: capsule, height: 28) => app.shift_subtitle_delay(-0.5)
                                    Button(id: subtitle_delay_reset, label: app.player.subtitle_delay_text, shape: capsule, height: 28, enabled: app.player.subtitle_delay < -0.05 || app.player.subtitle_delay > 0.05) => app.set_subtitle_delay(0.0)
                                    Button(id: subtitle_delay_later, label: tr! { "zh-Hans" => "+0.5s", "en" => "+0.5s" }, shape: capsule, height: 28) => app.shift_subtitle_delay(0.5)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "样式", "en" => "Style" }, style: caption) } Spacer }
                                Column(gap: 4, padding_x: 4, padding_y: 8) {
                                    Row(align: center) {
                                        Text(content: tr! { "zh-Hans" => "字号", "en" => "Font size" }) Spacer
                                        Text(content: tr! { "zh-Hans" => "{value}%", "en" => "{value}%"; value: app.player.subtitle_scale_percent })
                                    }
                                    Slider(id: subtitle_size, label: tr! { "zh-Hans" => "字号", "en" => "Font size" }, label_hidden: true, current: app.player.subtitle_size, continuous: true, min: 0, max: 1) => app.set_player_number("subtitle_size", app.player.subtitle_size)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "高清字幕", "en" => "High-resolution subtitles" }) Spacer Switch(id: subtitle_supersampling, label: tr! { "zh-Hans" => "高清字幕", "en" => "High-resolution subtitles" }, label_hidden: true, style: switch, checked: app.player.subtitle_supersampling) => app.set_subtitle_supersampling(app.player.subtitle_supersampling) }
                                Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "文字更清晰，大小不变；性能不足时自动降低精度。", "en" => "Sharper text at the same size; adjusts automatically for performance." }, style: caption) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, padding_x: 4, padding_y: 8, align: center) {
                                    Text(content: tr! { "zh-Hans" => "颜色", "en" => "Color" })
                                    Spacer
                                    Picker(id: subtitle_color, label: tr! { "zh-Hans" => "颜色", "en" => "Color" }, label_hidden: true, selected: app.player.subtitle_style.color, style: menu) => app.set_subtitle_color(app.player.subtitle_style.color)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, padding_x: 4, padding_y: 8, align: center) {
                                    Text(content: tr! { "zh-Hans" => "描边宽度", "en" => "Outline width" })
                                    Spacer
                                    NumberInput(id: subtitle_outline_width, label: tr! { "zh-Hans" => "描边宽度", "en" => "Outline width" }, label_hidden: true, current: app.player.subtitle_style.outline_width, min: 0, max: 10, step: 0.5, precision: 1) => app.set_subtitle_style_number("outline_width", app.player.subtitle_style.outline_width)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, padding_x: 4, padding_y: 8, align: center) {
                                    Text(content: tr! { "zh-Hans" => "阴影深度", "en" => "Shadow depth" })
                                    Spacer
                                    NumberInput(id: subtitle_shadow_depth, label: tr! { "zh-Hans" => "阴影深度", "en" => "Shadow depth" }, label_hidden: true, current: app.player.subtitle_style.shadow_depth, min: 0, max: 10, step: 0.5, precision: 1) => app.set_subtitle_style_number("shadow_depth", app.player.subtitle_style.shadow_depth)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Column(gap: 6, padding_x: 4, padding_y: 8) {
                                    Text(content: tr! { "zh-Hans" => "对齐", "en" => "Alignment" })
                                    Picker(id: subtitle_alignment, label: tr! { "zh-Hans" => "对齐", "en" => "Alignment" }, label_hidden: true, selected: app.player.subtitle_style.alignment, style: segmented) => app.set_subtitle_alignment(app.player.subtitle_style.alignment)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, padding_x: 4, padding_y: 8, align: center) {
                                    Text(content: tr! { "zh-Hans" => "垂直边距", "en" => "Vertical margin" })
                                    Spacer
                                    NumberInput(id: subtitle_margin_vertical, label: tr! { "zh-Hans" => "垂直边距", "en" => "Vertical margin" }, label_hidden: true, current: app.player.subtitle_style.margin_vertical, min: 0, max: 400, step: 10, precision: 0) => app.set_subtitle_style_number("margin_vertical", app.player.subtitle_style.margin_vertical)
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "粗体", "en" => "Bold" }) Spacer Switch(id: subtitle_bold, label: tr! { "zh-Hans" => "粗体", "en" => "Bold" }, label_hidden: true, style: switch, checked: app.player.subtitle_style.bold) => app.set_subtitle_style_switch("bold", app.player.subtitle_style.bold) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "覆盖 ASS 样式", "en" => "Override ASS style" }) Spacer Switch(id: subtitle_override_ass, label: tr! { "zh-Hans" => "覆盖 ASS 样式", "en" => "Override ASS style" }, label_hidden: true, style: switch, checked: app.player.subtitle_style.override_ass) => app.set_subtitle_style_switch("override_ass", app.player.subtitle_style.override_ass) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "字体", "en" => "Font" }, style: caption) } Spacer }
                                Column(gap: 8, padding_x: 4, padding_y: 6) {
                                    Row(gap: 6, align: center) {
                                        TextInput(id: subtitle_font_family, label: tr! { "zh-Hans" => "字体名称", "en" => "Font family" }, label_hidden: true, value: draft.subtitle_font_family, prompt: tr! { "zh-Hans" => "Noto Sans CJK SC", "en" => "Noto Sans CJK SC" }) => app.set_subtitle_font(draft.subtitle_font_family)
                                        Button(id: subtitle_font_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, shape: capsule, height: 28) => app.set_subtitle_font(draft.subtitle_font_family)
                                    }
                                    if app.player.subtitle_style.font_file != "" {
                                        Stack(variant: panel_secondary) {
                                            Text(content: app.player.subtitle_style.font_file, style: caption, lines: 1)
                                        }
                                    }
                                    Row(gap: 8, align: center) {
                                        if !window.tv {
                                            Button(id: subtitle_font_file, label: tr! { "zh-Hans" => "字体文件…", "en" => "Font file…" }, shape: capsule, height: 28, pick: draft.subtitle_font_file, files: ".ttf .otf .ttc") => app.attach_subtitle_font(draft.subtitle_font_file)
                                        }
                                        if app.player.subtitle_style.font_family != "" || app.player.subtitle_style.font_file != "" {
                                            Button(id: subtitle_font_clear, label: tr! { "zh-Hans" => "清除", "en" => "Clear" }, prominence: plain) => app.clear_subtitle_font()
                                        }
                                        Spacer
                                    }
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "轨道", "en" => "Tracks" }, style: caption) } Spacer }
                                // The media's own tracks, as the file names them.
                                ForEach(items: app.player.subtitle_tracks, key: id) |track| {
                                    Row(gap: 6, height: 46, padding_x: 4, align: center) {
                                        Button(id: subtitle_track, label: track.name, variant: player_picture, width: fill) {
                                            Row(gap: 12, height: 46, align: center) {
                                                Text(content: track.name, lines: 1) Spacer
                                                if app.player.subtitle_track == track.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                            }
                                        } => app.select_subtitle_track(track.id)
                                        if track.external {
                                            IconButton(id: remove_subtitle_track, icon: "trash", label: tr! { "zh-Hans" => "移除", "en" => "Remove" }, prominence: plain) => app.remove_subtitle_track(track.id)
                                        }
                                    }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                Button(id: subtitles_off, label: tr! { "zh-Hans" => "关闭字幕", "en" => "Subtitles off" }, variant: player_picture) {
                                    Row(gap: 12, height: 46, padding_x: 4, align: center) {
                                        Text(content: tr! { "zh-Hans" => "关闭字幕", "en" => "Subtitles off" }) Spacer
                                        if app.player.subtitle_track < 0 { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                    }
                                } => app.select_subtitle_track(-1)
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                            } }
                        PlayerTab::Picture => { Column(gap: 10, padding_y: 4) {
                                if draft.enhancement_page != "" {
                                    player_enhancement_subpage_header(app: app)
                                }
                                player_enhancement_content(app: app, show_telemetry: true)
                            } }
                        PlayerTab::Audio => { Column(gap: 0, appear: settings_page_in) {
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "音频", "en" => "Audio" }, style: caption) } Spacer }
                                Column(gap: 4, padding_x: 4, padding_y: 8) {
                                    Row(align: center) {
                                        Text(content: tr! { "zh-Hans" => "音量", "en" => "Volume" }) Spacer
                                        if app.player.muted {
                                            Text(content: tr! { "zh-Hans" => "已静音", "en" => "Muted" })
                                        } else {
                                            Text(content: tr! { "zh-Hans" => "{value}%", "en" => "{value}%"; value: app.player.volume_percent })
                                        }
                                    }
                                    Row(gap: 8, align: center) {
                                        if app.player.muted {
                                            IconButton(id: audio_unmute, icon: "speaker.slash.fill", label: tr! { "zh-Hans" => "取消静音", "en" => "Unmute" }, prominence: plain) => app.toggle_mute()
                                        } else {
                                            IconButton(id: audio_mute, icon: "speaker.wave.2", label: tr! { "zh-Hans" => "静音", "en" => "Mute" }, prominence: plain) => app.toggle_mute()
                                        }
                                        Slider(id: volume, label: tr! { "zh-Hans" => "音量", "en" => "Volume" }, label_hidden: true, current: app.player.volume, continuous: true, min: 0, max: 1) => app.set_player_number("volume", app.player.volume)
                                    }
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "音轨", "en" => "Audio tracks" }, style: caption) } Spacer }
                                ForEach(items: app.player.audio_tracks, key: id) |track| {
                                    Button(id: audio_track, label: track.name, variant: player_picture) {
                                        Row(gap: 12, height: 46, padding_x: 4, align: center) {
                                            Text(content: track.name, lines: 1) Spacer
                                            if app.player.audio_track == track.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                        }
                                    } => app.select_audio_track(track.id)
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                            } }
                        PlayerTab::Playlist => { Column(gap: 0, appear: settings_page_in) {
                                player_episodes(app: app)
                            } }
                        PlayerTab::Playback => { Column(gap: 0, appear: settings_page_in) {
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "播放", "en" => "Playback" }, style: caption) } Spacer }
                                if app.player.has_chapters {
                                    ForEach(items: app.player.chapters, key: id) |chapter| {
                                        Button(id: chapter, label: chapter.title, variant: player_picture) {
                                            Row(gap: 12, height: 40, padding_x: 4, align: center) {
                                                Text(content: tr! { "zh-Hans" => "{time, duration, mm:ss}", "en" => "{time, duration, mm:ss}"; time: chapter.start }, style: caption)
                                                Text(content: chapter.title, lines: 1) Spacer
                                                if app.player.current_chapter == chapter.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "当前章节", "en" => "Current chapter" }, icon: "checkmark", display: icon) } }
                                            }
                                        } => app.seek_chapter(chapter.id)
                                    }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / ending skip hint" }) Spacer Switch(id: skip_intro, label: tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / ending skip hint" }, label_hidden: true, style: switch, checked: app.player.skip_intro) => app.set_skip_intro(app.player.skip_intro) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "自动连播下一集", "en" => "Play next automatically" }) Spacer Switch(id: autoplay, label: tr! { "zh-Hans" => "自动连播下一集", "en" => "Play next automatically" }, label_hidden: true, style: switch, checked: app.preferences.autoplay) => app.set_preference("autoplay", app.preferences.autoplay) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                if app.player.plugin_menu_shown {
                                    Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, style: caption) } Spacer }
                                    player_plugin_settings(app: app)
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "导出", "en" => "Export" }, style: caption) } Spacer }
                                Column(gap: 8, padding_x: 4, padding_y: 8) {
                                    Row(gap: 8, align: center) {
                                        Text(content: tr! { "zh-Hans" => "GIF 时长", "en" => "GIF duration" })
                                        Spacer
                                        Switch(id: gif_3s, label: tr! { "zh-Hans" => "3s", "en" => "3s" }, checked: app.player.gif_duration_seconds == 3, style: button, shape: capsule, height: 28) => app.set_gif_duration(3)
                                        Switch(id: gif_5s, label: tr! { "zh-Hans" => "5s", "en" => "5s" }, checked: app.player.gif_duration_seconds == 5, style: button, shape: capsule, height: 28) => app.set_gif_duration(5)
                                        Switch(id: gif_8s, label: tr! { "zh-Hans" => "8s", "en" => "8s" }, checked: app.player.gif_duration_seconds == 8, style: button, shape: capsule, height: 28) => app.set_gif_duration(8)
                                    }
                                    Row(gap: 8, align: center) {
                                        Text(content: tr! { "zh-Hans" => "画质", "en" => "Quality" })
                                        Spacer
                                        Picker(id: gif_quality, label: tr! { "zh-Hans" => "画质", "en" => "Quality" }, label_hidden: true, selected: app.player.gif_quality) => app.set_gif_quality(app.player.gif_quality)
                                    }
                                    Row(gap: 8, align: center) {
                                        if app.player.exporting_gif {
                                            Button(id: exporting_gif, label: tr! { "zh-Hans" => "导出中…", "en" => "Exporting…" }, shape: capsule, height: 30, enabled: false) => app.export_gif()
                                        } else {
                                            Button(id: export_gif, icon: "film", label: tr! { "zh-Hans" => "导出 GIF", "en" => "Export GIF" }, shape: capsule, height: 30, enabled: app.video) => app.export_gif()
                                        }
                                        Button(id: panel_screenshot, icon: "camera", label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, shape: capsule, height: 30) => app.screenshot()
                                        Spacer
                                    }
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(height: 34, padding_x: 4) { Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "信息与诊断", "en" => "Info and Diagnostics" }, style: caption) } Spacer }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "播放内核", "en" => "Playback engine" }) Spacer Stack(variant: panel_secondary) { Text(content: tr! { "zh-Hans" => "liberika", "en" => "liberika" }, style: body) } }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "视频", "en" => "Video" }) Spacer Stack(variant: panel_secondary) { Text(content: app.player.video_info, style: body) } }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                if app.player.container_info != "" {
                                    Row(gap: 12, padding_x: 4, padding_y: 10, align: center) {
                                        Text(content: tr! { "zh-Hans" => "封装", "en" => "Container" })
                                        Spacer
                                        Stack(variant: panel_secondary) { Text(content: app.player.container_info, style: body, lines: 2) }
                                    }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                if app.player.diagnostics_summary != "" {
                                    Column(gap: 0, padding_x: 4, padding_y: 8) {
                                        Stack(variant: document_block, align: leading) {
                                            Row(padding: 8) {
                                                Text(content: app.player.diagnostics_summary, style: code, lines: 6)
                                                Spacer
                                            }
                                        }
                                    }
                                    Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) { Text(content: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }) Spacer Switch(id: debug_hud, label: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }, label_hidden: true, style: switch, checked: app.player.debug_hud) => app.set_debug_hud(app.player.debug_hud) }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                                Row(gap: 12, height: 46, padding_x: 4, align: center) {
                                    Text(content: tr! { "zh-Hans" => "诊断日志", "en" => "Diagnostics" })
                                    Spacer
                                    Button(id: panel_export_diagnostics, label: tr! { "zh-Hans" => "导出", "en" => "Export" }, shape: capsule, height: 28) => app.export_diagnostics()
                                }
                                Canvas(height: 0.5) { Shape(kind: rect, fill: control.border, opacity: 0.55) }
                            } }
                    }
                }
            }
        }
    }
}

#[component]
pub fn player_episodes(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 4, padding_x: 4, padding_y: 8) {
            ForEach(items: app.player.episode_list, key: id) |episode| {
                Switch(id: episode, label: episode.name, checked: app.player.queue_index == episode.id, style: button) => app.select_episode(episode.id)
            }
        }
    }
}

/// Subtitle and audio tracks open together, beside the button that selects them.
#[component]
pub fn player_subtitle_menu(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        PopoverButton(id: subtitles, label: tr! { "zh-Hans" => "字幕与音轨", "en" => "Subtitles and audio tracks" }, icon: "text.rectangle", presented: draft.tracks_open) {
            Stack(appearance: dark, tint: text.primary) {
                Column(gap: 12, width: 340, padding: 4) {
                    Row(align: center) {
                        Text(content: tr! { "zh-Hans" => "字幕与音轨", "en" => "Subtitles and audio tracks" }, style: title3)
                        Spacer
                        if !window.tv {
                            Button(id: external_subtitle, label: tr! { "zh-Hans" => "添加外挂", "en" => "Add external" }, icon: "plus", shape: capsule, height: 28, pick: draft.subtitle_file, files: ".ass .ssa .srt .vtt") => app.attach_subtitle(draft.subtitle_file)
                        }
                    }
                    Stack(height: 320) {
                        ScrollView {
                            Column(gap: 14) {
                                Column(gap: 6) {
                                    Stack(variant: panel_secondary) {
                                        Row(padding_x: 4) {
                                            Text(content: tr! { "zh-Hans" => "字幕轨道", "en" => "Subtitle tracks" }, style: caption)
                                            Spacer
                                        }
                                    }
                                    Stack(variant: row_group) {
                                        Column(gap: 2, padding: 4) {
                                            Button(id: no_subtitle, label: tr! { "zh-Hans" => "关闭字幕", "en" => "Subtitles off" }, variant: row) {
                                                Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                                    Text(content: tr! { "zh-Hans" => "关闭字幕", "en" => "Subtitles off" }) Spacer
                                                    if app.player.subtitle_track < 0 { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                                }
                                            } => app.select_subtitle_track(-1)
                                            ForEach(items: app.player.subtitle_tracks, key: id) |track| {
                                                Row(gap: 4, align: center) {
                                                    Button(id: quick_subtitle_track, label: track.name, variant: row, width: fill) {
                                                        Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                                            Text(content: track.name, lines: 1) Spacer
                                                            if app.player.subtitle_track == track.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                                        }
                                                    } => app.select_subtitle_track(track.id)
                                                    if track.external {
                                                        IconButton(id: quick_remove_subtitle, icon: "trash", label: tr! { "zh-Hans" => "移除", "en" => "Remove" }, prominence: plain) => app.remove_subtitle_track(track.id)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                Column(gap: 6) {
                                    Stack(variant: panel_secondary) {
                                        Row(padding_x: 4) {
                                            Text(content: tr! { "zh-Hans" => "音频轨道", "en" => "Audio tracks" }, style: caption)
                                            Spacer
                                        }
                                    }
                                    Stack(variant: row_group) {
                                        Column(gap: 2, padding: 4) {
                                            ForEach(items: app.player.audio_tracks, key: id) |track| {
                                                Button(id: quick_audio_track, label: track.name, variant: row) {
                                                    Row(gap: 10, height: 32, padding_x: 4, align: center) {
                                                        Text(content: track.name, lines: 1) Spacer
                                                        if app.player.audio_track == track.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                                    }
                                                } => app.select_audio_track(track.id)
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The television's subtitles capsule: as the others, without files to
/// pick.
#[component]
pub fn player_tv_subtitle_menu(app: erika::Client) -> impl View {
    ui! {
        if app.player.subtitle_track >= 0 {
            Menu(id: subtitles_tv, label: app.player.subtitle_name, icon: "text.rectangle", shape: capsule, height: 46) {
                MenuItem(id: subtitle_tracks_tv, label: tr! { "zh-Hans" => "字幕轨道…", "en" => "Subtitle tracks…" }) => app.player_tab(PlayerTab::Subtitles)
                MenuItem(id: no_subtitle_tv, label: tr! { "zh-Hans" => "关闭字幕", "en" => "Subtitles off" }) => app.select_subtitle_track(-1)
                Divider
                MenuItem(id: audio_tracks_tv, label: tr! { "zh-Hans" => "音轨…", "en" => "Audio tracks…" }) => app.player_tab(PlayerTab::Audio)
            }
        } else {
            Menu(id: subtitles_off_tv, label: tr! { "zh-Hans" => "关闭", "en" => "Off" }, icon: "text.rectangle", shape: capsule, height: 46) {
                MenuItem(id: subtitle_tracks_off_tv, label: tr! { "zh-Hans" => "字幕轨道…", "en" => "Subtitle tracks…" }) => app.player_tab(PlayerTab::Subtitles)
                Divider
                MenuItem(id: audio_tracks_off_tv, label: tr! { "zh-Hans" => "音轨…", "en" => "Audio tracks…" }) => app.player_tab(PlayerTab::Audio)
            }
        }
    }
}

/// Available only inside a recognized interval; remains reachable when controls hide.
#[component]
pub fn player_skip_button(app: erika::Client) -> impl View {
    ui! {
        if app.player.skip_kind == SkipKind::Opening {
            Button(id: skip_opening, label: tr! { "zh-Hans" => "跳过片头", "en" => "Skip opening" }, icon: "forward.end.fill", shape: capsule) => app.skip_segment()
        } else if app.player.skip_kind == SkipKind::Ending {
            Button(id: skip_ending, label: tr! { "zh-Hans" => "跳过片尾", "en" => "Skip ending" }, icon: "forward.end.fill", shape: capsule) => app.skip_segment()
        }
    }
}

#[component]
pub fn matching_show_summary(show: MatchingShow, detailed: bool) -> impl View {
    ui! {
        Row(gap: 14, align: top) {
            if show.poster.url != "" {
                Image(source: show.poster, width: 72, height: 108, fit: cover, corner: 8, label: show.name)
            } else {
                Stack(variant: matching_poster, width: 72, height: 108) {
                    Label(title: tr! { "zh-Hans" => "暂无海报", "en" => "No poster" }, icon: "photo", display: icon)
                }
            }
            Column(gap: 7) {
                Text(content: show.name, style: headline, lines: 2)
                Row(gap: 8) {
                    if show.kind != "" { Text(content: show.kind, style: caption, emphasis: secondary) }
                    if show.episode_count > 0 {
                        Text(content: tr! { "zh-Hans" => "{count} 集", "en" => "{count} episodes"; count: show.episode_count }, style: caption, emphasis: secondary)
                    }
                    Spacer
                }
                if show.summary != "" {
                    if detailed {
                        Text(content: show.summary, style: body, lines: 5, emphasis: secondary)
                    } else {
                        Text(content: show.summary, style: body, lines: 3, emphasis: secondary)
                    }
                } else if show.loading {
                    Text(content: tr! { "zh-Hans" => "正在加载简介…", "en" => "Loading synopsis…" }, style: caption, emphasis: secondary)
                } else {
                    Text(content: tr! { "zh-Hans" => "暂无简介", "en" => "No synopsis available" }, style: caption, emphasis: secondary)
                }
            }
            if !detailed {
                Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "选择集数", "en" => "Choose episode" }, icon: "chevron.right", display: icon) }
            }
        }
    }
}

#[component]
pub fn player_matching(app: erika::Client, #[session] draft: PlayerDraft) -> impl View {
    ui! {
        Column(gap: 14, width: if window.short || window.compact || window.medium { 340 } else { 420 }, padding: 8) {
            Text(content: tr! { "zh-Hans" => "绑定", "en" => "Binding" }, style: title3)
            Picker(id: match_target, label: tr! { "zh-Hans" => "绑定对象", "en" => "Binding target" }, label_hidden: true, selected: app.matching.target, style: segmented) => app.set_matching_target(app.matching.target)
            Row(gap: 10) {
                TextInput(id: match_query, label: tr! { "zh-Hans" => "作品名称", "en" => "Show title" }, label_hidden: true, prompt: tr! { "zh-Hans" => "输入作品名称", "en" => "Search by title" }, value: draft.match_query) => app.search_matching(draft.match_query)
                Button(id: search, label: tr! { "zh-Hans" => "搜索", "en" => "Search" }, shape: capsule, height: 32, prominence: prominent) => app.search_matching(draft.match_query)
            }
            if app.matching.error != "" { Text(content: app.matching.error, style: caption) }
            if let Some(show) = app.matching.selected {
                Row {
                    Button(id: match_back, label: tr! { "zh-Hans" => "返回搜索结果", "en" => "Back to results" }, icon: "chevron.left", shape: capsule, height: 30) => app.back_to_match_results()
                    Spacer
                }
                Stack(height: if window.short || window.compact || window.medium { 200 } else { 350 }) {
                    ScrollView {
                        Column(gap: 12) {
                            Stack(variant: matching_detail) { Column(padding: 12) { matching_show_summary(show: show, detailed: true) } }
                            ForEach(items: app.matching.seasons, key: id) |season| {
                                Button(id: match_season, label: season.name, width: fill, shape: capsule, height: 34) {
                                    Row(gap: 8) {
                                        Text(content: season.name)
                                        Spacer
                                        if app.matching.season == season.id { Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "已选择", "en" => "Selected" }, icon: "checkmark", display: icon) } }
                                    }
                                } => app.choose_match_season(season.id)
                            }
                            if app.matching.loading { Progress(label: tr! { "zh-Hans" => "正在加载集数…", "en" => "Loading episodes…" }) }
                            ForEach(items: app.matching.episodes, key: id) |episode| {
                                Button(id: match_episode, label: episode.name, width: fill, variant: matching_card, enabled: !app.matching.loading) {
                                    Row(gap: 12, align: center, height: 24) {
                                        Text(content: episode.name, lines: 1)
                                        Spacer
                                        Stack(variant: player_text) { Label(title: tr! { "zh-Hans" => "匹配", "en" => "Match" }, icon: "link", display: icon) }
                                    }
                                } => app.confirm_match_episode(episode.id)
                            }
                        }
                    }
                }
            } else {
                if app.matching.target == MatchingTarget::Content {
                    Button(id: match_none, label: tr! { "zh-Hans" => "不绑定媒体", "en" => "Leave media unbound" }, shape: capsule, height: 30) => app.block_media_match()
                }
                Stack(height: if window.short || window.compact || window.medium { 200 } else { 350 }) {
                    ScrollView {
                        Column(gap: 10) {
                            if app.matching.loading { Progress(label: tr! { "zh-Hans" => "正在搜索…", "en" => "Searching…" }) }
                            ForEach(items: app.matching.shows, key: id) |show| {
                                Button(id: match_show, label: show.name, width: fill, variant: matching_card, enabled: !app.matching.loading) {
                                    matching_show_summary(show: show, detailed: false)
                                } => app.choose_match_show(show.id)
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Native modal shown while waiting for online danmaku before starting playback.
#[component]
pub fn danmaku_preload_dialog(app: erika::Client) -> impl View {
    ui! {
        if app.player.loading.active {
            Modal(width: 360, appear: pop_in, disappear: fade) {
                Column(gap: 14, padding: 20) {
                    if app.player.loading.title != "" {
                        Text(content: app.player.loading.title, style: title3, lines: 2)
                    }
                    Progress(label: app.player.loading.stage)
                    Row(gap: 10, align: center) {
                        Spacer
                        Button(id: cancel_danmaku_preload, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shortcut: app.keys.back) => app.cancel_danmaku_preload()
                        Button(id: skip_danmaku_preload, label: tr! { "zh-Hans" => "直接播放", "en" => "Play now" }, prominence: prominent) => app.skip_danmaku_preload()
                    }
                }
            } => app.cancel_danmaku_preload()
        }
    }
}
