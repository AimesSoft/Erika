//! Desktop search palette, measured from design/next-screens.js and next.css.
#[cfg(feature = "bern-module-anime")]
use crate::MainPage;
use crate::phone::PhoneSettings;
use crate::{AppWindows, ErikaDraft};
use bern::prelude::*;
#[cfg(feature = "bern-module-anime")]
use erika_anime_protocol::anime;
use erika_protocol::erika::{self, Appearance, SettingsPage};

/// What the search finds; `phone`: the phone's search, whose settings open
/// in the phone's own pages.
#[component]
pub fn search_results(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    windows: AppWindows,
    phone: bool,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Query(id: commands, query: app.search_actions(draft.query)) |actions| {
            if (build.modules.anime && app.modules.anime) {
              Query(id: shows, query: anime.search(draft.query)) |found| {
                Column(gap: 0) {
                    if found.has_shows {
                        Column(gap: 0, padding_x: 12) {
                            Canvas(height: 10)
                            Text(content: tr! { "zh-Hans" => "番剧", "en" => "Shows" }, style: caption, emphasis: secondary, line_height: 15)
                            Canvas(height: 6)
                        }
                        ScrollView(axis: horizontal) {
                            Row(gap: 12, padding_x: 12, padding_y: 4, align: top) {
                                ForEach(items: found.shows, key: id) |show| {
                                    SearchItem(id: show, label: show.title, navigation: false) {
                                        // A television's posters are 96 wide (`.tv-sr .pp`).
                                        Column(gap: 5, width: if window.tv { 96 } else { 70 }) {
                                            Image(source: show.poster_thumb, width: if window.tv { 96 } else { 70 }, height: if window.tv { 144 } else { 105 }, fit: cover, corner: poster, label: show.title)
                                            Text(content: show.title, style: caption, lines: 1, line_height: 15)
                                        }
                                    } => anime.open_from_search(show.id)
                                }
                            }
                        }
                        Canvas(height: 4)
                    }
                    if found.has_continuing {
                        Column(gap: 0, padding_x: 12) {
                            Canvas(height: 10)
                            Text(content: tr! { "zh-Hans" => "继续播放", "en" => "Continue Watching" }, style: caption, emphasis: secondary, line_height: 15)
                            Canvas(height: 6)
                        }
                        ForEach(items: found.continuing, key: id) |episode| {
                            SearchItem(id: continue_show, label: episode.title, icon: "play", detail: episode.chapter, hint: tr! { "zh-Hans" => "↵", "en" => "↵" }) => anime.continue_from_search(episode.id)
                        }
                    }
                    search_commands(app: app, windows: windows, actions: actions, phone: phone)
                    if !found.has_shows && actions.empty {
                        Row(padding: 30, align: center) {
                            Spacer
                            Text(content: tr! { "zh-Hans" => "没有找到「{query}」", "en" => "No results for “{query}”"; query: draft.query }, emphasis: secondary)
                            Spacer
                        }
                    }
                }
              }
            } else {
                Column(gap: 0) {
                    search_commands(app: app, windows: windows, actions: actions, phone: phone)
                    if actions.empty {
                        Row(padding: 30, align: center) {
                            Spacer
                            Text(content: tr! { "zh-Hans" => "没有找到「{query}」", "en" => "No results for “{query}”"; query: draft.query }, emphasis: secondary)
                            Spacer
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn search_commands(
    app: erika::Client,
    windows: AppWindows,
    actions: erika::SearchActions,
    phone: bool,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Column(gap: 0) {
            if actions.has_settings {
                Column(gap: 0, padding_x: 12) {
                    Canvas(height: 10)
                    Text(content: tr! { "zh-Hans" => "设置", "en" => "Settings" }, style: caption, emphasis: secondary, line_height: 15)
                    Canvas(height: 6)
                }
                // The phone opens a setting in its own pages, at the section
                // it is in, and its way out returns to the search; the
                // settings window is the desktop's.
                if phone {
                    if actions.theme {
                        SearchItem(id: theme_phone, label: tr! { "zh-Hans" => "主题色", "en" => "Accent Color" }, icon: "paintpalette", detail: tr! { "zh-Hans" => "设置 › 外观", "en" => "Settings › Appearance" }) => draft.phone_settings.set(PhoneSettings::Appearance)
                    }
                    if actions.danmaku {
                        SearchItem(id: danmaku_phone, label: tr! { "zh-Hans" => "弹幕不透明度", "en" => "Danmaku Opacity" }, icon: "text.bubble", detail: tr! { "zh-Hans" => "设置 › 弹幕", "en" => "Settings › Danmaku" }) => draft.phone_settings.set(PhoneSettings::Danmaku)
                    }
                    if actions.skip_intro {
                        SearchItem(id: skip_intro_phone, label: tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / Ending Skip Hint" }, icon: "play", detail: tr! { "zh-Hans" => "设置 › 播放", "en" => "Settings › Playback" }) => draft.phone_settings.set(PhoneSettings::Player)
                    }
                    if actions.optional {
                        SearchItem(id: optional_phone, label: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, icon: "square.grid.2x2", detail: tr! { "zh-Hans" => "设置", "en" => "Settings" }) => draft.phone_settings.set(PhoneSettings::Optional)
                    }
                    if actions.plugins {
                        SearchItem(id: plugins_phone, label: tr! { "zh-Hans" => "插件市场", "en" => "Plugin Marketplace" }, icon: "puzzlepiece.extension", detail: tr! { "zh-Hans" => "设置 › 插件", "en" => "Settings › Plugins" }) => draft.phone_settings.set(PhoneSettings::Plugins)
                    }
                    // As the list, the phone offers shortcuts only with a keyboard.
                    if actions.keys && window.keyboard {
                        SearchItem(id: keys_phone, label: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, icon: "keyboard", detail: tr! { "zh-Hans" => "设置", "en" => "Settings" }) => draft.phone_settings.set(PhoneSettings::Keys)
                    }
                } else {
                    if draft.query != "" {
                        Query(id: search_settings, query: app.find_settings(draft.query)) |results| {
                            ForEach(items: results, key: id) |result| {
                                SearchItem(id: setting_item, label: result.item, icon: "gearshape", detail: result.page) => app.open_settings_page(result.page)
                            }
                        }
                    } else {
                        if actions.theme {
                            SearchItem(id: theme, label: tr! { "zh-Hans" => "主题色", "en" => "Accent Color" }, icon: "paintpalette", detail: tr! { "zh-Hans" => "设置 › 外观", "en" => "Settings › Appearance" }) => app.open_settings_page(SettingsPage::Appearance)
                        }
                        if actions.danmaku {
                            SearchItem(id: danmaku, label: tr! { "zh-Hans" => "弹幕不透明度", "en" => "Danmaku Opacity" }, icon: "text.bubble", detail: tr! { "zh-Hans" => "设置 › 弹幕", "en" => "Settings › Danmaku" }) => app.open_settings_page(SettingsPage::Danmaku)
                        }
                        if actions.skip_intro {
                            SearchItem(id: skip_intro, label: tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / Ending Skip Hint" }, icon: "play", detail: tr! { "zh-Hans" => "设置 › 播放", "en" => "Settings › Playback" }) => app.open_settings_page(SettingsPage::Player)
                        }
                        if actions.optional {
                            SearchItem(id: optional, label: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, icon: "square.grid.2x2", detail: tr! { "zh-Hans" => "设置", "en" => "Settings" }) => app.open_settings_page(SettingsPage::Optional)
                        }
                        if actions.plugins {
                            SearchItem(id: plugins, label: tr! { "zh-Hans" => "插件市场", "en" => "Plugin Marketplace" }, icon: "puzzlepiece.extension", detail: tr! { "zh-Hans" => "设置 › 插件", "en" => "Settings › Plugins" }) => app.open_settings_page(SettingsPage::Plugins)
                        }
                        if actions.keys {
                            SearchItem(id: keys, label: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, icon: "keyboard", detail: tr! { "zh-Hans" => "设置", "en" => "Settings" }) => app.open_settings_page(SettingsPage::Keys)
                        }
                    }
                }
            }
            if actions.has_operations {
                Column(gap: 0, padding_x: 12) {
                    Canvas(height: 10)
                    Text(content: tr! { "zh-Hans" => "操作", "en" => "Actions" }, style: caption, emphasis: secondary, line_height: 15)
                    Canvas(height: 6)
                }
                // A television has no files to open.
                if actions.open_file && !window.tv {
                    SearchItem(id: open_file, label: tr! { "zh-Hans" => "打开文件…", "en" => "Open File…" }, icon: "folder", hint: app.open_key, pick: draft.file, files: "video") => app.open_file(draft.file)
                }
                if build.modules.anime && actions.schedule {
                    SearchItem(id: schedule, label: tr! { "zh-Hans" => "新番表", "en" => "Airing Schedule" }, icon: "calendar") => draft.page.set(MainPage::New)
                }
                if actions.dark {
                    SearchItem(id: dark, label: tr! { "zh-Hans" => "切换深色模式", "en" => "Toggle Dark Mode" }, icon: "moon") => app.set_appearance(if app.appearance == Appearance::Dark { Appearance::Light } else { Appearance::Dark })
                }
            }
        }
    }
}
