//! Pure playback (design 10.2, next-screens.js `renderIdle`, next.css
//! `.i-frame` and `.i-recent`): with no module adding pages the window has
//! no sidebar and is the frame before a picture is in it. The frame stands
//! at (103, 64) 1074 × 604 in the 1280 × 800 window and grows into the
//! full-window player when opened; what played last lists under it.
use crate::phone::{
    PhoneSettings, phone_mini_player, phone_mini_player_props, phone_settings, phone_settings_props,
};
use crate::{AppWindows, ErikaDraft};
use bern::prelude::*;
#[cfg(feature = "bern-module-anime")]
use erika_anime_protocol::anime;
use erika_protocol::erika;

#[bern::session]
pub struct PureDraft {
    /// The video picked or dropped last, and the folder.
    pub file: MediaSource,
    pub folder: MediaSource,
    /// Whether a video is held above the frame.
    pub over: bool,
    /// The link being typed.
    pub link: String,
}

/// The desktop window with no pages: the settings at the trailing end of
/// the bar, the empty frame and the recent videos in the window's scene,
/// which scales as the player's does.
#[component]
pub fn pure_window(app: erika::Client, windows: AppWindows) -> impl View {
    ui! {
        // The scene is the whole window, as the player's is, so the frame
        // meets the player's frame; the bar stands over it.
        Stack(variant: app_background, align: top_leading, under_bars: true) {
            // `renderTb` with no pages: the settings alone (`.c-ib`).
            Toolbar {
                Spacer
                IconButton(id: pure_settings, icon: "gearshape", label: tr! { "zh-Hans" => "设置", "en" => "Settings" }, shortcut: app.keys.settings) => windows.settings.open()
            }
            if window.short || window.compact || window.medium {
                ScaleBox(width: 844, height: 390) {
                    Stack(width: 844, height: 390, align: top_leading) {
                        Positioned(x: 62, y: 44, width: 720, height: 248) {
                            pure_frame_compact(app: app)
                        }
                        Positioned(x: 62, y: 310, width: 720, height: 61.5) {
                            pure_recents(app: app)
                        }
                    }
                }
            } else {
                ScaleBox(width: 1280, height: 800) {
                    Stack(width: 1280, height: 800, align: top_leading) {
                        Positioned(x: 103, y: 64, width: 1074, height: 604.125) {
                            pure_frame(app: app)
                        }
                        // 22 points under the frame (`.i-recent`).
                        Positioned(x: 103, y: 690.125, width: 1074, height: 61.5) {
                            pure_recents(app: app)
                        }
                    }
                }
            }
            if app.link_prompt {
                pure_link(app: app)
            } else if app.link_resolving {
                link_resolving(app: app)
            }
        }
    }
}

/// Compact drop frame sized for short/landscape viewports inside the 844 × 390 scene.
#[component]
pub fn pure_frame_compact(app: erika::Client, #[session] draft: PureDraft) -> impl View {
    ui! {
        Drop(id: pure_drop_compact, label: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, value: draft.file, files: "video", over: draft.over) {
            Stack(width: 720, height: 248, nudge: draft.over, appear: pure_frame_in) {
                if draft.over {
                    Canvas(width: 720, height: 248) {
                        Shape(kind: rounded, corner: card, fill: accent, opacity: 0.08)
                        Shape(kind: rounded, x: 1, y: 1, width: 718, height: 246, corner: frame_edge, stroke: accent, stroke_width: 2)
                        Shape(kind: rounded, x: 10.75, y: 10.75, width: 698.5, height: 226.5, corner: frame_dash, stroke: accent, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                } else {
                    Canvas(width: 720, height: 248) {
                        Shape(kind: rounded, corner: card, fill: fill.subtle)
                        Shape(kind: rounded, x: 1, y: 1, width: 718, height: 246, corner: frame_edge, stroke: text.placeholder, stroke_width: 2)
                        Shape(kind: rounded, x: 10.75, y: 10.75, width: 698.5, height: 226.5, corner: frame_dash, stroke: text.placeholder, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                }
                Column(gap: 0, align: center) {
                    Stack(variant: pure_symbol, width: 44, height: 44, align: center) {
                        Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 36)
                    }
                    Canvas(height: 10)
                    Text(content: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, style: title3)
                    Canvas(height: 6)
                    Text(content: tr! { "zh-Hans" => "支持文件、文件夹、链接和字幕文件", "en" => "Files, folders, links and subtitle files work" }, style: caption, emphasis: secondary)
                    Canvas(height: 16)
                    Row(gap: 10, align: center) {
                        Button(id: pure_compact_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 36, prominence: prominent, variant: primary, pick: draft.file, files: "video", shortcut: app.keys.open_file) => app.open_file(draft.file)
                        Button(id: pure_compact_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" }, shape: capsule, height: 32, pick: draft.folder, files: "folder") => app.open_folder(draft.folder)
                        Button(id: pure_compact_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                    }
                }
            }
        } => app.open_file(draft.file)
    }
}

/// `.i-frame`: the neutral fill inside a 2-point outline and a dashed one
/// 10 points in; a video held above turns both to the accent and the frame
/// wobbles. The film, the words and the three ways to open stand in the
/// middle.
#[component]
pub fn pure_frame(app: erika::Client, #[session] draft: PureDraft) -> impl View {
    ui! {
        Drop(id: pure_drop, label: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, value: draft.file, files: "video", over: draft.over) {
            Stack(width: 1074, height: 604.125, nudge: draft.over, appear: pure_frame_in) {
                if draft.over {
                    Canvas(width: 1074, height: 604.125) {
                        Shape(kind: rounded, corner: card, fill: accent, opacity: 0.08)
                        Shape(kind: rounded, x: 1, y: 1, width: 1072, height: 602.125, corner: frame_edge, stroke: accent, stroke_width: 2)
                        Shape(kind: rounded, x: 10.75, y: 10.75, width: 1052.5, height: 582.625, corner: frame_dash, stroke: accent, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                } else {
                    Canvas(width: 1074, height: 604.125) {
                        Shape(kind: rounded, corner: card, fill: fill.subtle)
                        Shape(kind: rounded, x: 1, y: 1, width: 1072, height: 602.125, corner: frame_edge, stroke: text.placeholder, stroke_width: 2)
                        Shape(kind: rounded, x: 10.75, y: 10.75, width: 1052.5, height: 582.625, corner: frame_dash, stroke: text.placeholder, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                }
                // 56 + 14 + 34 + 8 + 18 + 26 + 42 points, in the middle.
                Column(gap: 0, align: center) {
                    Stack(variant: pure_symbol, width: 56, height: 56, align: center) {
                        Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 48)
                    }
                    Canvas(height: 14)
                    Text(content: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, style: title2, line_height: 34)
                    Canvas(height: 8)
                    Text(content: tr! { "zh-Hans" => "支持文件、文件夹、链接和字幕文件，也可以按 {key}", "en" => "Files, folders, links and subtitle files work, or press {key}"; key: app.open_key }, style: body, emphasis: secondary, line_height: 18)
                    Canvas(height: 26)
                    Row(gap: 10, align: center) {
                        Button(id: pure_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 42, prominence: prominent, variant: primary, pick: draft.file, files: "video", shortcut: app.keys.open_file) => app.open_file(draft.file)
                        Button(id: pure_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" }, shape: capsule, height: 32, pick: draft.folder, files: "folder") => app.open_folder(draft.folder)
                        Button(id: pure_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                    }
                }
            }
        } => app.open_file(draft.file)
    }
}

/// `.i-recent`: the recent videos 14 points apart, then 「继续上次」 at the
/// trailing end, which space also presses. They rise in one after another
/// (`stagger(…, 160, 10, 50)`).
#[component]
pub fn pure_recents(app: erika::Client) -> impl View {
    ui! {
        Row(gap: 14, align: center, stagger: 0.05) {
            ForEach(items: app.recents, key: name) |recent| {
                // `.i-rc`: 6 inside, the picture 88 wide, the words 10 after.
                Button(id: pure_recent, label: recent.name, variant: recent_row, width: fill, appear: recent_in, appear_delay: 0.16) {
                    Row(gap: 10, align: center) {
                        Stack(align: bottom_leading, variant: thumbnail) {
                            Image(source: recent.still, width: 88, height: 49.5, fit: cover, corner: thumb, label: recent.name)
                            // `.x-prog`: the bar 3 points high, black at 35 %
                            // (the light appearance's label) under the accent.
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
                            Text(content: recent.name, style: headline, font_size: 13, lines: 1, line_height: 19)
                            Text(content: tr! { "zh-Hans" => "剩 {left, duration, m:ss}", "en" => "{left, duration, m:ss} left"; left: recent.remaining }, style: caption, emphasis: secondary, line_height: 18)
                        }
                        Spacer
                    }
                } => app.play_recent(recent.name)
            }
            // `.i-key`: the button with its key (`kbd`) after the words,
            // once something played.
            if app.has_recents {
            Button(id: continue_last, label: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, shape: capsule, height: 32, shortcut: app.keys.play_pause, appear: recent_in, appear_delay: 0.16) {
                Row(gap: 6, align: center) {
                    Label(title: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, icon: "play.fill", display: icon, font_size: 11)
                    // In the platform's button font, as its other buttons
                    // (`.c-btn`: 13 on Apple's, 14 on Fluent).
                    Text(content: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, style: control, lines: 1)
                    Stack(variant: key_chip, height: 17, align: center) {
                        Row(gap: 0, padding_x: 6, align: center) {
                            Text(content: tr! { "zh-Hans" => "空格", "en" => "Space" }, style: caption2, font_size: 11, lines: 1)
                        }
                    }
                }
            } => app.continue_last()
            }
        }
    }
}

/// A plugin resolving a link: the items it offers to play, or that it is
/// still working on the link.
#[component]
pub fn link_resolving(app: erika::Client) -> impl View {
    ui! {
        if app.link_choosing {
            Modal(width: 440, appear: pop_in, disappear: fade) {
                Column(gap: 12, padding: 20) {
                    if "" != app.link_choice_title {
                        Text(content: app.link_choice_title, style: title3, lines: 2)
                    } else {
                        Text(content: tr! { "zh-Hans" => "选择要播放的内容", "en" => "Choose What to Play" }, style: title3)
                    }
                    ScrollView {
                        Column(gap: 4) {
                            ForEach(items: app.link_choices, key: id) |choice| {
                                if choice.preferred {
                                    Button(id: link_choice_preferred, label: choice.title, prominence: prominent) => app.choose_link(choice.id)
                                } else {
                                    Button(id: link_choice, label: choice.title, prominence: plain) => app.choose_link(choice.id)
                                }
                            }
                        }
                    }
                    Row(gap: 10, align: center) {
                        Spacer
                        Button(id: link_choice_cancel, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shortcut: app.keys.back) => app.cancel_link()
                    }
                }
            }
        } else {
            Modal(width: 360, appear: pop_in, disappear: fade) {
                Column(gap: 12, padding: 20) {
                    Text(content: tr! { "zh-Hans" => "正在解析链接…", "en" => "Resolving the link…" }, style: title3)
                    Row(gap: 10, align: center) {
                        Spacer
                        Button(id: link_resolving_cancel, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shortcut: app.keys.back) => app.cancel_link()
                    }
                }
            }
        }
    }
}

/// 「打开链接…」: a link to play, an http(s) or magnet address.
#[component]
pub fn pure_link(app: erika::Client, #[session] draft: PureDraft) -> impl View {
    ui! {
        Modal(width: 420, appear: pop_in, disappear: fade) {
            Column(gap: 12, padding: 20) {
                Text(content: tr! { "zh-Hans" => "打开链接", "en" => "Open Link" }, style: title3)
                TextInput(id: pure_link_field, label: tr! { "zh-Hans" => "链接", "en" => "Link" }, label_hidden: true, value: draft.link, prompt: tr! { "zh-Hans" => "http(s):// 或 magnet: 链接", "en" => "An http(s):// or magnet: link" }) => app.open_link(draft.link)
                if app.link_invalid {
                    Stack(variant: link_error, align: leading) {
                        Text(content: tr! { "zh-Hans" => "链接要以 http://、https:// 或 magnet: 开头", "en" => "A link starts with http://, https:// or magnet:" }, style: caption, lines: 2)
                    }
                }
                Row(gap: 10, align: center) {
                    Spacer
                    Button(id: pure_link_cancel, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shortcut: app.keys.back) => app.show_link_prompt(false)
                    Button(id: pure_link_open, label: tr! { "zh-Hans" => "打开", "en" => "Open" }, prominence: prominent, shortcut: app.keys.confirm) => app.open_link(draft.link)
                }
            }
        }
    }
}

/// The phone with no pages (`phHTML('idle')`, 390 × 844): no tab bar, the
/// settings at the top right, the frame 16:9 across the width, then a
/// column of ways to open and the recent videos in a grouped list. What
/// plays stays in a mini player 24 points above the bottom.
#[component]
pub fn phone_pure(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Stack(variant: phone_page, align: bottom) {
            if draft.phone_settings == PhoneSettings::Closed {
                phone_pure_page(app: app)
            } else {
                phone_settings(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
            }
            // `.x-pmini` with no tab bar: 12 from the sides, 24 above the
            // screen's bottom edge, on the system's glass.
            if app.playing && !app.expanded {
                Stack(align: bottom, under_bars: true, appear: fade, disappear: fade) {
                    Column(gap: 0, padding_x: 12) {
                        ControlGroup(height: 48) {
                            phone_mini_player(app: app)
                        }
                        Canvas(height: 24)
                    }
                }
            }
            if app.link_prompt {
                pure_link(app: app)
            } else if app.link_resolving {
                link_resolving(app: app)
            }
        }
    }
}

/// `phHTML('idle')`: the header row 54 points down, the frame 70 under it,
/// the ways to open 18, 10 and 10 apart, the note, and 「最近播放」.
#[component]
pub fn phone_pure_page(
    app: erika::Client,
    #[session] draft: ErikaDraft,
    #[session] pure: PureDraft,
) -> impl View {
    ui! {
        Form(appear: page_in, gap: 2, row_height: 44) {
            Section(style: plain) {
                Column(gap: 0) {
                    Canvas(height: 7)
                    Row(gap: 0, height: 48, align: center) {
                        Spacer
                        ControlGroup(label: tr! { "zh-Hans" => "页面操作", "en" => "Page actions" }, height: 44) {
                            Slot(id: phone_header_settings)
                        }
                    }
                    Canvas(height: 70)
                    Drop(id: phone_pure_drop, label: tr! { "zh-Hans" => "打开一个视频", "en" => "Open a video" }, value: pure.file, files: "video", over: pure.over) {
                        Stack(width: 358, height: 201.375, nudge: pure.over, appear: pure_frame_in) {
                            if pure.over {
                                Canvas(width: 358, height: 201.375) {
                                    Shape(kind: rounded, corner: card, fill: accent, opacity: 0.08)
                                    Shape(kind: rounded, x: 1, y: 1, width: 356, height: 199.375, corner: frame_edge, stroke: accent, stroke_width: 2)
                                    Shape(kind: rounded, x: 10.75, y: 10.75, width: 336.5, height: 179.875, corner: frame_dash, stroke: accent, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                                }
                            } else {
                                Canvas(width: 358, height: 201.375) {
                                    Shape(kind: rounded, corner: card, fill: fill.subtle)
                                    Shape(kind: rounded, x: 1, y: 1, width: 356, height: 199.375, corner: frame_edge, stroke: text.placeholder, stroke_width: 2)
                                    Shape(kind: rounded, x: 10.75, y: 10.75, width: 336.5, height: 179.875, corner: frame_dash, stroke: text.placeholder, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                                }
                            }
                            // 40 + 14 + 24 + 8 + 15 points, in the middle.
                            Column(gap: 0, align: center) {
                                Stack(variant: pure_symbol, width: 40, height: 40, align: center) {
                                    Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 34)
                                }
                                Canvas(height: 14)
                                Text(content: tr! { "zh-Hans" => "打开一个视频", "en" => "Open a video" }, style: title3, line_height: 24)
                                Canvas(height: 8)
                                Text(content: tr! { "zh-Hans" => "从「文件」App、相册或链接打开", "en" => "From the Files app, Photos or a link" }, style: caption, emphasis: secondary, line_height: 15)
                            }
                        }
                    } => app.open_file(pure.file)
                    Canvas(height: 18)
                    Button(id: phone_pure_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", width: fill, shape: capsule, height: 42, prominence: prominent, variant: phone_main, pick: pure.file, files: "video") => app.open_file(pure.file)
                    Canvas(height: 10)
                    Row(gap: 10, align: center) {
                        Button(id: phone_pure_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" }, width: fill, shape: capsule, height: 32, pick: pure.folder, files: "folder") => app.open_folder(pure.folder)
                        Button(id: phone_pure_open_link, label: tr! { "zh-Hans" => "打开链接", "en" => "Open Link" }, width: fill, shape: capsule, height: 32) => app.show_link_prompt(true)
                    }
                    if app.has_recents {
                        Canvas(height: 10)
                        Button(id: phone_continue_last, label: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, icon: "play.fill", width: fill, shape: capsule, height: 32) => app.continue_last()
                    }
                    Canvas(height: 10)
                    // `.x-mut`, 2 points in.
                    Row(gap: 0, padding_x: 2) {
                        Text(content: tr! { "zh-Hans" => "在别的 App 里选「打开方式 › Erika」也能直接播放（对应电脑上把文件拖进窗口）。", "en" => "Choose Open With › Erika in another app to play right away (as dropping a file into the window does on a computer)." }, style: caption, emphasis: secondary, line_height: 15, lines: 3)
                    }
                    Canvas(height: 8)
                }
            }
            // `.c-list` under its label (`.c-glabel`): the picture 72 wide.
            if app.has_recents {
            Section(title: tr! { "zh-Hans" => "最近播放", "en" => "Recently Played" }, padding_x: 14, padding_y: 6) {
                ForEach(items: app.recents, key: name) |recent| {
                    Button(id: phone_recent, label: recent.name) {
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
            // Room under the list for the mini player floating over the
            // page's foot, so the last row can scroll above it.
            if app.playing && !app.expanded {
                Section(style: plain) {
                    Canvas(height: 72)
                }
            }
        }
    }
}
