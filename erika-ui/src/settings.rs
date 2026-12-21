//! Settings from design/next-screens.js and next.css (Apple desktop).
//! A native grouped form on every page (design 10.9: "苹果是分组列表"),
//! a 220-point sidebar, and the title bar named after the page. All
//! preference changes go through the owning engine's protocol.
use crate::AppWindows;
#[cfg(feature = "bern-module-account")]
use crate::account::{
    account_dialogs, account_dialogs_props, account_profile, account_profile_props,
};
use crate::plugin_info::{plugin_actions, plugin_actions_props, plugin_info, plugin_info_props};
use bern::prelude::*;
#[cfg(feature = "bern-module-anime")]
use erika_anime_protocol::anime;
use erika_protocol::erika::{self, *};
#[bern::session]
pub struct SettingsDraft {
    pub page: SettingsPage,
    pub query: String,
    pub danmaku_file: MediaSource,
    pub danmaku_font_file: MediaSource,
    pub danmaku_font_family: String,
    pub danmaku_block_word: String,
    pub http_proxy: String,
    /// The pages pushed over 「账号同步」.
    pub sync_path: Vec<SyncPage>,
}

/// The pages 「账号同步」 opens; the sync module draws each.
#[bern::value]
pub enum SyncPage {
    #[label(tr! { "zh-Hans" => "同步口令", "en" => "Sync Passphrase" })]
    Passphrase,
    #[label(tr! { "zh-Hans" => "WebDAV 同步", "en" => "WebDAV Sync" })]
    Webdav,
    #[label(tr! { "zh-Hans" => "备份文件", "en" => "Backup File" })]
    Backup,
    #[label(tr! { "zh-Hans" => "同步的内容", "en" => "What Is Synced" })]
    Contents,
}
#[component]
pub fn settings(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    windows: AppWindows,
    #[session] draft: SettingsDraft,
) -> impl View {
    ui! {
        Stack {
        if app.settings_open_revision > 0 {
            Watch(value: app.settings_open_revision) => draft.page.set(app.settings_page)
        }
        if window.tv {
            tv_settings(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
        } else {
        Stack(variant: app_window, align: bottom, reduce_motion: app.preferences.reduce_motion) {
            SplitView {
                Sidebar(id: settings_sections, width: 220, selection: draft.page) {
                    Search(id: settings_search, value: draft.query, prompt: tr! { "zh-Hans" => "搜索设置", "en" => "Search settings" }, shortcut: app.keys.search) {
                        if "" != draft.query {
                            Query(id: settings_results, query: app.find_settings(draft.query), empty: tr! { "zh-Hans" => "没有匹配的设置", "en" => "No matching settings" }) |results| {
                                ForEach(items: results, key: id) |result| {
                                    Button(id: settings_result, label: result.item, variant: row, clears: draft.query) {
                                        Column(gap: 2) {
                                            Text(content: result.item)
                                            Text(content: result.page, style: caption, emphasis: secondary)
                                        }
                                    } => draft.page.set(result.page)
                                }
                            }
                        }
                    }
                    if build.modules.account && app.features.account {
                        SidebarItem(value: SettingsPage::Account, label: tr! { "zh-Hans" => "账号", "en" => "Account" }, icon: "person.crop.circle")
                    }
                    SidebarItem(value: SettingsPage::General, label: tr! { "zh-Hans" => "通用", "en" => "General" }, icon: "gearshape")
                    SidebarItem(value: SettingsPage::Appearance, label: tr! { "zh-Hans" => "外观", "en" => "Appearance" }, icon: "paintpalette")
                    SidebarItem(value: SettingsPage::Player, label: tr! { "zh-Hans" => "播放", "en" => "Playback" }, icon: "play")
                    if (build.modules.danmaku && app.features.danmaku) {
                        SidebarItem(value: SettingsPage::Danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, icon: "text.bubble")
                    }
                    if (build.modules.library && app.features.library) {
                        SidebarItem(value: SettingsPage::Library, label: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, icon: "film.stack")
                    }
                    if (build.modules.anime && app.features.anime) {
                        SidebarItem(value: SettingsPage::Anime, label: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, icon: "calendar")
                    }
                    if (build.modules.sync && app.features.sync) {
                        SidebarItem(value: SettingsPage::Sync, label: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, icon: "arrow.triangle.2.circlepath")
                    }
                    if (build.modules.sources && app.features.sources) {
                        SidebarItem(value: SettingsPage::Sources, label: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, icon: "server.rack")
                    }
                    if (build.modules.remote && app.features.remote) {
                        SidebarItem(value: SettingsPage::Remote, label: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, icon: "wifi")
                    }
                    if (build.modules.downloads && app.features.downloads) {
                        SidebarItem(value: SettingsPage::Downloads, label: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, icon: "arrow.down.circle")
                    }
                    if (build.modules.enhance && app.features.enhance) {
                        SidebarItem(value: SettingsPage::Enhance, label: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, icon: "sparkles")
                    }
                    Section(title: tr! { "zh-Hans" => "扩展", "en" => "Extensions" }) {
                        SidebarItem(value: SettingsPage::Optional, label: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, icon: "square.grid.2x2")
                        if app.features.plugins {
                            SidebarItem(value: SettingsPage::Plugins, label: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, icon: "puzzlepiece.extension")
                        }
                        if window.keyboard {
                            SidebarItem(value: SettingsPage::Keys, label: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, icon: "keyboard")
                        }
                        SidebarItem(value: SettingsPage::Logs, label: tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" }, icon: "note.text")
                        SidebarItem(value: SettingsPage::About, label: tr! { "zh-Hans" => "关于", "en" => "About" }, icon: "info.circle")
                    }
                }
                Detail {
                    match draft.page {
                        SettingsPage::Account => {
                            if build.modules.account && app.features.account {
                                settings_account(app: app, settings_window: true)
                            } else {
                                settings_general(app: app)
                            }
                        }
                        SettingsPage::General => { settings_general(app: app) }
                        SettingsPage::Appearance => { settings_appearance(app: app) }
                        SettingsPage::Player => { settings_player(app: app) }
                        #[cfg(feature = "bern-module-danmaku")]
                        SettingsPage::Danmaku => { settings_danmaku(app: app) }
                        #[cfg(feature = "bern-module-library")]
                        SettingsPage::Library => { settings_library(app: app) }
                        #[cfg(feature = "bern-module-anime")]
                        SettingsPage::Anime => { settings_anime(anime: anime) }
                        #[cfg(feature = "bern-module-sync")]
                        SettingsPage::Sync => { settings_sync() }
                        #[cfg(feature = "bern-module-sources")]
                        SettingsPage::Sources => { settings_module_placeholder(app: app) }
                        #[cfg(feature = "bern-module-remote")]
                        SettingsPage::Remote => { Slot(id: settings_remote) }
                        #[cfg(feature = "bern-module-downloads")]
                        SettingsPage::Downloads => { settings_downloads(app: app) }
                        #[cfg(feature = "bern-module-enhance")]
                        SettingsPage::Enhance => { settings_enhance(app: app) }
                        SettingsPage::Optional => { settings_optional(app: app) }
                        SettingsPage::Plugins => { settings_plugins(app: app) }
                        SettingsPage::Keys => { settings_keys(app: app) }
                        SettingsPage::Logs => { settings_logs(app: app) }
                        SettingsPage::About => { settings_about(app: app) }
                        #[cfg(any(not(feature = "bern-module-danmaku"), not(feature = "bern-module-enhance"), not(feature = "bern-module-anime"), not(feature = "bern-module-library"), not(feature = "bern-module-sync"), not(feature = "bern-module-sources"), not(feature = "bern-module-remote"), not(feature = "bern-module-downloads")))]
                        _ => {}
                    }
                }
            }
            if let Some(notice) = app.notice {
                Toast(content: notice, key: app.notice_revision, duration: 3)
            }
        }
        }
        if build.modules.account && app.features.account {
            account_dialogs(app: app, settings_window: true)
        }
        if app.plugin_panel.has_message {
            plugin_message(app: app)
        }
        // 「关于 Erika」 and 「Erika 帮助」 open over the main window, which
        // comes forward when they open from in front of the settings.
        if app.about_dialog || app.help_dialog {
            Watch(value: app.about_dialog) => windows.main.open()
        }
        }
    }
}

/// 「账号同步」: the sync's state, and the pages it opens, pushed over it.
#[cfg(feature = "bern-module-sync")]
#[component]
pub fn settings_sync(#[session] draft: SettingsDraft) -> impl View {
    ui! {
        Navigation(path: draft.sync_path) {
            // Each page stands on the detail's color, as the first does.
            Stack(variant: detail_page, align: top_leading) {
                Form(title: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, variant: settings_form, appear: settings_page_in) {
                    Slot(id: settings_sync_status)
                    Section {
                        NavLink(id: sync_passphrase_page, route: SyncPage::Passphrase) {
                            Text(content: tr! { "zh-Hans" => "同步口令", "en" => "Sync Passphrase" }, style: body)
                        }
                        NavLink(id: sync_webdav_page, route: SyncPage::Webdav) {
                            Text(content: tr! { "zh-Hans" => "WebDAV 同步", "en" => "WebDAV Sync" }, style: body)
                        }
                        // A television has no files to pick.
                        if !window.tv {
                            NavLink(id: sync_backup_page, route: SyncPage::Backup) {
                                Text(content: tr! { "zh-Hans" => "备份文件", "en" => "Backup File" }, style: body)
                            }
                        }
                        NavLink(id: sync_contents_page, route: SyncPage::Contents) {
                            Text(content: tr! { "zh-Hans" => "同步的内容", "en" => "What Is Synced" }, style: body)
                        }
                    }
                }
            }
            Destination |page| {
                Stack(variant: detail_page, align: top_leading) {
                    match page {
                        SyncPage::Passphrase => { Slot(id: settings_sync_passphrase) }
                        SyncPage::Webdav => { Slot(id: settings_sync_webdav) }
                        SyncPage::Backup => { Slot(id: settings_sync_backup) }
                        SyncPage::Contents => { Slot(id: settings_sync_contents) }
                    }
                }
            }
        }
    }
}

/// The page the settings show.
#[component]
pub fn settings_page(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[session] draft: SettingsDraft,
) -> impl View {
    ui! {
        Column(gap: 0) {
            match draft.page {
                SettingsPage::Account => {
                    if build.modules.account && app.features.account {
                        settings_account(app: app, settings_window: true)
                    } else {
                        settings_general(app: app)
                    }
                }
                SettingsPage::General => { settings_general(app: app) }
                SettingsPage::Appearance => { settings_appearance(app: app) }
                SettingsPage::Player => { settings_player(app: app) }
                #[cfg(feature = "bern-module-danmaku")]
                SettingsPage::Danmaku => { settings_danmaku(app: app) }
                #[cfg(feature = "bern-module-library")]
                SettingsPage::Library => { settings_library(app: app) }
                #[cfg(feature = "bern-module-anime")]
                SettingsPage::Anime => { settings_anime(anime: anime) }
                #[cfg(feature = "bern-module-sync")]
                SettingsPage::Sync => { settings_sync() }
                #[cfg(feature = "bern-module-sources")]
                SettingsPage::Sources => { settings_module_placeholder(app: app) }
                #[cfg(feature = "bern-module-remote")]
                SettingsPage::Remote => { Slot(id: settings_remote) }
                #[cfg(feature = "bern-module-downloads")]
                SettingsPage::Downloads => { settings_downloads(app: app) }
                #[cfg(feature = "bern-module-enhance")]
                SettingsPage::Enhance => { settings_enhance(app: app) }
                SettingsPage::Optional => { settings_optional(app: app) }
                SettingsPage::Plugins => { settings_plugins(app: app) }
                SettingsPage::Keys => { settings_keys(app: app) }
                SettingsPage::Logs => { settings_logs(app: app) }
                SettingsPage::About => { settings_about(app: app) }
                #[cfg(any(not(feature = "bern-module-danmaku"), not(feature = "bern-module-enhance"), not(feature = "bern-module-anime"), not(feature = "bern-module-library"), not(feature = "bern-module-sync"), not(feature = "bern-module-sources"), not(feature = "bern-module-remote"), not(feature = "bern-module-downloads")))]
                _ => {}
            }
        }
    }
}

/// The settings on a television (`openSettings` on the television): the
/// whole screen, the prototype's 1280 × 720 scene. The pages stand in a
/// 300-point panel 8 in from the edges (`.s-side`) with the search above
/// them, 46-point rows without symbols; the page's title (22 / 600) and
/// its form to the right; the close button in the top right corner. The
/// remote's Back closes them too.
#[component]
pub fn tv_settings(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    windows: AppWindows,
    #[session] draft: SettingsDraft,
) -> impl View {
    ui! {
        Stack(under_bars: true, reduce_motion: app.preferences.reduce_motion) {
            ScaleBox(width: 1280, height: 720) {
                Stack(variant: onboarding_page, width: 1280, height: 720, align: top_leading) {
                    Positioned(x: 8, y: 8, width: 300, height: 704) {
                        Stack(variant: settings_tv_side, width: 300, height: 704, align: top_leading) {
                            // The television searches its settings from the search
                            // tab, whose results list them; the panel holds the
                            // pages alone.
                            Column(gap: 0, padding_x: 10, padding_y: 14) {
                                ScrollView {
                                    Column(gap: 2) {
                                    // The remote starts on the first page (`.c-navi.on`).
                                    Button(id: tv_settings_general, label: tr! { "zh-Hans" => "通用", "en" => "General" }, variant: settings_tv_nav, default_focus: true) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::General || (draft.page == SettingsPage::Account && !app.features.account) {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "通用", "en" => "General" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::General)
                                    if build.modules.account && app.features.account {
                                    Button(id: tv_settings_account, label: tr! { "zh-Hans" => "账号", "en" => "Account" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Account {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "账号", "en" => "Account" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Account)
                                    }
                                    Button(id: tv_settings_appearance, label: tr! { "zh-Hans" => "外观", "en" => "Appearance" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Appearance {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "外观", "en" => "Appearance" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Appearance)
                                    Button(id: tv_settings_player, label: tr! { "zh-Hans" => "播放", "en" => "Playback" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Player {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "播放", "en" => "Playback" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Player)
                                    if (build.modules.danmaku && app.features.danmaku) {
                                        Button(id: tv_settings_danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Danmaku {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Danmaku)
                                    }
                                    if (build.modules.library && app.features.library) {
                                        Button(id: tv_settings_library, label: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Library {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Library)
                                    }
                                    if (build.modules.anime && app.features.anime) {
                                        Button(id: tv_settings_anime, label: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Anime {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Anime)
                                    }
                                    if (build.modules.sync && app.features.sync) {
                                        Button(id: tv_settings_sync, label: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Sync {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Sync)
                                    }
                                    if (build.modules.sources && app.features.sources) {
                                        Button(id: tv_settings_sources, label: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Sources {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Sources)
                                    }
                                    if (build.modules.remote && app.features.remote) {
                                        Button(id: tv_settings_remote, label: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Remote {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Remote)
                                    }
                                    if (build.modules.downloads && app.features.downloads) {
                                        Button(id: tv_settings_downloads, label: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Downloads {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Downloads)
                                    }
                                    if (build.modules.enhance && app.features.enhance) {
                                        Button(id: tv_settings_enhance, label: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Enhance {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Enhance)
                                    }
                                    Row(gap: 0, padding_x: 14, padding_y: 8) {
                                        Text(content: tr! { "zh-Hans" => "扩展", "en" => "Extensions" }, style: caption, emphasis: secondary)
                                        Spacer
                                    }
                                    Button(id: tv_settings_optional, label: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Optional {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Optional)
                                    if app.features.plugins {
                                        Button(id: tv_settings_plugins, label: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, variant: settings_tv_nav) {
                                            Stack(width: 280, height: 46, align: leading) {
                                                if draft.page == SettingsPage::Plugins {
                                                    Canvas {
                                                        Shape(kind: capsule, fill: fill.strong)
                                                    }
                                                }
                                                Row(gap: 0, padding_x: 16) {
                                                    Text(content: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, lines: 1)
                                                    Spacer
                                                }
                                            }
                                        } => draft.page.set(SettingsPage::Plugins)
                                    }
                                    Button(id: tv_settings_keys, label: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Keys {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Keys)
                                    Button(id: tv_settings_logs, label: tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::Logs {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::Logs)
                                    Button(id: tv_settings_about, label: tr! { "zh-Hans" => "关于", "en" => "About" }, variant: settings_tv_nav) {
                                        Stack(width: 280, height: 46, align: leading) {
                                            if draft.page == SettingsPage::About {
                                                Canvas {
                                                    Shape(kind: capsule, fill: fill.strong)
                                                }
                                            }
                                            Row(gap: 0, padding_x: 16) {
                                                Text(content: tr! { "zh-Hans" => "关于", "en" => "About" }, lines: 1)
                                                Spacer
                                            }
                                        }
                                    } => draft.page.set(SettingsPage::About)
                                    }
                                }
                            }
                        }
                    }
                    Positioned(x: 336, y: 14, width: 860, height: 28) {
                        Row(gap: 0) {
                            if draft.page == SettingsPage::Account && !app.features.account {
                                Text(content: tr! { "zh-Hans" => "通用", "en" => "General" }, style: title3, lines: 1)
                            } else {
                                Text(content: draft.page, style: title3, lines: 1)
                            }
                            Spacer
                        }
                    }
                    Positioned(x: 1220, y: 5, width: 46, height: 46) {
                        IconButton(id: tv_settings_close, icon: "xmark", label: tr! { "zh-Hans" => "关闭", "en" => "Close" }, height: 46) => windows.settings.close()
                    }
                    Positioned(x: 322, y: 56, width: 944, height: 664) {
                        settings_page(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
                    }
                    if let Some(notice) = app.notice {
                        Positioned(x: 322, y: 600, width: 944, height: 80) {
                            Toast(content: notice, key: app.notice_revision, duration: 3)
                        }
                    }
                }
            }
        }
    }
}

/// 「账号」: both providers use the same profile and open the shared login
/// dialog. Only their data and authentication commands differ.
#[cfg(feature = "bern-module-account")]
#[component]
pub fn settings_account(
    app: erika::Client,
    settings_window: bool,
    #[session] draft: SettingsDraft,
) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "账号", "en" => "Account" }, variant: settings_form, appear: settings_page_in) {
            Section(title: tr! { "zh-Hans" => "弹弹play 账号", "en" => "dandanplay account" }) {
                account_profile(app: app, bangumi: false, settings_window: settings_window, named: false, signed_in: app.account_status.signed_in, name: app.account_status.name, user: app.account_status.user, picture: app.account_status.avatar, busy: app.account_status.busy, message: app.account_status.error)
            }
            Section(title: tr! { "zh-Hans" => "Bangumi 账号", "en" => "Bangumi account" }) {
                account_profile(app: app, bangumi: true, settings_window: settings_window, named: false, signed_in: app.bangumi.signed_in, name: app.bangumi.name, user: app.bangumi.email, picture: app.bangumi.avatar, busy: app.bangumi.busy, message: app.bangumi.error)
            }
        }
    }
}

#[component]
pub fn settings_general(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "通用", "en" => "General" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::General)
            Section(title: tr! { "zh-Hans" => "启动", "en" => "Startup" }) {
                Picker(id: startup, label: tr! { "zh-Hans" => "启动时打开", "en" => "Open at startup" }, selected: app.preferences.startup, style: menu) => app.set_startup(app.preferences.startup)
                Picker(id: playback_end, label: tr! { "zh-Hans" => "播放结束后", "en" => "When playback ends" }, selected: app.preferences.playback_end, style: menu) => app.set_playback_end(app.preferences.playback_end)
            }
            Section(title: tr! { "zh-Hans" => "语言", "en" => "Language" }) {
                Picker(id: language, label: tr! { "zh-Hans" => "界面语言", "en" => "Interface language" }, selected: app.preferences.language, style: menu) => app.set_language(app.preferences.language)
            }
            plugin_settings_sections(app: app, page: SettingsPage::General)
        }
    }
}
#[component]
pub fn settings_appearance(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "外观", "en" => "Appearance" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Appearance)
            appearance_accent(app: app)
            appearance_mode(app: app)
            // The television's icon cannot change.
            if !window.tv {
                app_icon_choices(app: app)
            }
            plugin_settings_sections(app: app, page: SettingsPage::Appearance)
        }
    }
}

/// 「主题色」 of Appearance, on the desktop's page and the phone's.
#[component]
pub fn appearance_accent(app: erika::Client) -> impl View {
    ui! {
            Section(title: tr! { "zh-Hans" => "主题色", "en" => "Accent color" }) {
                Row(gap: 12, align: center) {
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "主题色", "en" => "Accent color" }, style: body)
                        Text(content: tr! { "zh-Hans" => "取自 Erika 图标，传给系统作为强调色", "en" => "From the Erika icon, used as the system accent" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Row(gap: 8, align: center) {
                        Button(id: accent_crimson, label: tr! { "zh-Hans" => "绯红", "en" => "Crimson" }, variant: theme_swatch) {
                            Column(gap: 6, width: 38, align: center) {
                                Stack(variant: crimson_swatch, width: 30, height: 30) {
                                    if app.accent == Accent::Crimson {
                                        Canvas(width: 30, height: 30) {
                                            Shape(kind: ellipse, x: 1, y: 1, width: 28, height: 28, stroke: text.primary, stroke_width: 2)
                                        }
                                    }
                                }
                                Text(content: tr! { "zh-Hans" => "绯红", "en" => "Crimson" }, style: caption, emphasis: secondary)
                            }
                        }
                        => app.set_accent(Accent::Crimson)
                        Button(id: accent_ultramarine, label: tr! { "zh-Hans" => "群青", "en" => "Ultramarine" }, variant: theme_swatch) {
                            Column(gap: 6, width: 38, align: center) {
                                Stack(variant: ultramarine_swatch, width: 30, height: 30) {
                                    if app.accent == Accent::Ultramarine {
                                        Canvas(width: 30, height: 30) {
                                            Shape(kind: ellipse, x: 1, y: 1, width: 28, height: 28, stroke: text.primary, stroke_width: 2)
                                        }
                                    }
                                }
                                Text(content: tr! { "zh-Hans" => "群青", "en" => "Ultramarine" }, style: caption, emphasis: secondary)
                            }
                        }
                        => app.set_accent(Accent::Ultramarine)
                        Button(id: accent_neon, label: tr! { "zh-Hans" => "荧绿", "en" => "Neon" }, variant: theme_swatch) {
                            Column(gap: 6, width: 38, align: center) {
                                Stack(variant: neon_swatch, width: 30, height: 30) {
                                    if app.accent == Accent::Neon {
                                        Canvas(width: 30, height: 30) {
                                            Shape(kind: ellipse, x: 1, y: 1, width: 28, height: 28, stroke: text.primary, stroke_width: 2)
                                        }
                                    }
                                }
                                Text(content: tr! { "zh-Hans" => "荧绿", "en" => "Neon" }, style: caption, emphasis: secondary)
                            }
                        }
                        => app.set_accent(Accent::Neon)
                        Button(id: accent_ribbon, label: tr! { "zh-Hans" => "缎带粉", "en" => "Ribbon Pink" }, variant: theme_swatch) {
                            Column(gap: 6, width: 38, align: center) {
                                Stack(variant: ribbon_swatch, width: 30, height: 30) {
                                    if app.accent == Accent::Ribbon {
                                        Canvas(width: 30, height: 30) {
                                            Shape(kind: ellipse, x: 1, y: 1, width: 28, height: 28, stroke: text.primary, stroke_width: 2)
                                        }
                                    }
                                }
                                Text(content: tr! { "zh-Hans" => "缎带粉", "en" => "Ribbon Pink" }, style: caption, emphasis: secondary)
                            }
                        }
                        => app.set_accent(Accent::Ribbon)
                    }
                }
            }
    }
}

/// 「明暗」 and reduced motion of Appearance.
#[component]
pub fn appearance_mode(app: erika::Client) -> impl View {
    ui! {
            Section(title: tr! { "zh-Hans" => "外观", "en" => "Appearance" }) {
                Picker(id: appearance, label: tr! { "zh-Hans" => "明暗", "en" => "Appearance" }, selected: app.appearance, style: segmented) => app.set_appearance(app.appearance)
                Row(gap: 12, align: center) {
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "减少动态效果", "en" => "Reduce motion" }, style: body)
                        Text(content: tr! { "zh-Hans" => "弹簧动画换成 150ms 淡入淡出", "en" => "Replace springs with a 150ms crossfade" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: reduce_motion, label: tr! { "zh-Hans" => "减少动态效果", "en" => "Reduce motion" }, checked: app.preferences.reduce_motion, style: switch, label_hidden: true) => app.set_preference("reduce_motion", app.preferences.reduce_motion)
                }
            }
    }
}

/// 「应用图标」 in the desktop's Appearance: the icons the system can show,
/// as GitHub lists its own. The phone's Appearance pushes them as a page.
#[component]
pub fn app_icon_choices(app: erika::Client) -> impl View {
    ui! {
        Section(title: tr! { "zh-Hans" => "应用图标", "en" => "App Icon" }) {
            app_icon_default(app: app)
            app_icon_skin(app: app)
        }
    }
}

/// The phone's 「应用图标」 page, pushed from Appearance; the page's title
/// names the list.
#[component]
pub fn settings_app_icon(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "应用图标", "en" => "App Icon" }, variant: settings_form, appear: settings_page_in) {
            Section {
                app_icon_default(app: app)
                app_icon_skin(app: app)
            }
        }
    }
}

/// One icon of the list: the picture on its plate, its name, a check by
/// the one shown.
#[component]
pub fn app_icon_default(app: erika::Client) -> impl View {
    ui! {
        Button(id: app_icon_default, label: tr! { "zh-Hans" => "默认", "en" => "Default" }, variant: row) {
            Row(gap: if window.compact { 14.0 } else { 12.0 }, align: center) {
                Image(source: "design/brand/erika-icon-export/png/app-thumb/erika-app-thumb-256.png", width: if window.compact { 56.0 } else { 40.0 }, height: if window.compact { 56.0 } else { 40.0 }, label: tr! { "zh-Hans" => "默认图标", "en" => "Default icon" })
                Text(content: tr! { "zh-Hans" => "默认", "en" => "Default" }, style: body)
                Spacer
                if app.app_icon == AppIcon::Default {
                    Stack(variant: app_icon_check) { Label(title: tr! { "zh-Hans" => "正在使用", "en" => "In use" }, icon: "checkmark", display: icon, font_size: 19) }
                }
            }
        }
        => app.set_app_icon(AppIcon::Default)
    }
}
#[component]
pub fn app_icon_skin(app: erika::Client) -> impl View {
    ui! {
        Button(id: app_icon_skin, label: tr! { "zh-Hans" => "肤色", "en" => "Skin" }, variant: row) {
            Row(gap: if window.compact { 14.0 } else { 12.0 }, align: center) {
                Image(source: "design/brand/erika-icon-export/skin/png/app-thumb/erika-app-thumb-256.png", width: if window.compact { 56.0 } else { 40.0 }, height: if window.compact { 56.0 } else { 40.0 }, label: tr! { "zh-Hans" => "肤色图标", "en" => "Skin icon" })
                Text(content: tr! { "zh-Hans" => "肤色", "en" => "Skin" }, style: body)
                Spacer
                if app.app_icon == AppIcon::Skin {
                    Stack(variant: app_icon_check) { Label(title: tr! { "zh-Hans" => "正在使用", "en" => "In use" }, icon: "checkmark", display: icon, font_size: 19) }
                }
            }
        }
        => app.set_app_icon(AppIcon::Skin)
    }
}
#[component]
pub fn settings_player(app: erika::Client, #[session] draft: SettingsDraft) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "播放", "en" => "Playback" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.preferences.is_windows) => app.visit_settings_page(SettingsPage::Player)
            Watch(value: app.preferences.http_proxy) => draft.http_proxy.set(app.preferences.http_proxy)
            Section(title: tr! { "zh-Hans" => "播放", "en" => "Playback" }) {
                Picker(id: speed, label: tr! { "zh-Hans" => "默认倍速", "en" => "Default speed" }, selected: app.preferences.speed, style: menu) => app.set_speed(app.preferences.speed)
                Switch(id: skip_segments, label: tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / ending skip hint" }, checked: app.player.skip_intro, style: switch) => app.set_skip_intro(app.player.skip_intro)
                Switch(id: remember_position, label: tr! { "zh-Hans" => "记住播放位置", "en" => "Remember playback position" }, checked: app.preferences.remember_position, style: switch) => app.set_preference("remember_position", app.preferences.remember_position)
                Switch(id: autoplay, label: tr! { "zh-Hans" => "自动连播下一集", "en" => "Automatically play next episode" }, checked: app.preferences.autoplay, style: switch) => app.set_preference("autoplay", app.preferences.autoplay)
                Picker(id: player_back, label: tr! { "zh-Hans" => "播放时返回", "en" => "Back while playing" }, selected: app.preferences.player_back, style: menu) => app.set_player_back(app.preferences.player_back)
            }
            Section(title: tr! { "zh-Hans" => "输出与渲染", "en" => "Output and Rendering" }) {
                Switch(id: hardware_decode, label: tr! { "zh-Hans" => "硬件解码", "en" => "Hardware decoding" }, checked: app.preferences.hardware_decode, style: switch) => app.set_preference("hardware_decode", app.preferences.hardware_decode)
                if app.preferences.is_android {
                    Picker(id: decode_backend_android, label: tr! { "zh-Hans" => "解码后端", "en" => "Decode backend" }, selected: app.preferences.decode_backend, style: menu) {
                        PickerOption(value: DecodeBackend::Auto, label: tr! { "zh-Hans" => "自动", "en" => "Auto" })
                        PickerOption(value: DecodeBackend::Software, label: tr! { "zh-Hans" => "软件解码", "en" => "Software" })
                        PickerOption(value: DecodeBackend::MediaCodec, label: tr! { "zh-Hans" => "MediaCodec（Surface 直通）", "en" => "MediaCodec (Surface)" })
                        PickerOption(value: DecodeBackend::MediaCodecByteBuffer, label: tr! { "zh-Hans" => "MediaCodec（ByteBuffer）", "en" => "MediaCodec (ByteBuffer)" })
                    } => app.set_decode_backend(app.preferences.decode_backend)
                } else if app.preferences.is_linux {
                    Picker(id: decode_backend_linux, label: tr! { "zh-Hans" => "解码后端", "en" => "Decode backend" }, selected: app.preferences.decode_backend, style: menu) {
                        PickerOption(value: DecodeBackend::Auto, label: tr! { "zh-Hans" => "自动", "en" => "Auto" })
                        PickerOption(value: DecodeBackend::Software, label: tr! { "zh-Hans" => "软件解码", "en" => "Software" })
                        PickerOption(value: DecodeBackend::Cuda, label: tr! { "zh-Hans" => "CUDA / NVDEC", "en" => "CUDA / NVDEC" })
                        PickerOption(value: DecodeBackend::Vaapi, label: tr! { "zh-Hans" => "VA-API", "en" => "VA-API" })
                    } => app.set_decode_backend(app.preferences.decode_backend)
                } else if app.preferences.is_windows {
                    Picker(id: decode_backend_windows, label: tr! { "zh-Hans" => "解码后端", "en" => "Decode backend" }, selected: app.preferences.decode_backend, style: menu) {
                        PickerOption(value: DecodeBackend::Auto, label: tr! { "zh-Hans" => "自动", "en" => "Auto" })
                        PickerOption(value: DecodeBackend::Software, label: tr! { "zh-Hans" => "软件解码", "en" => "Software" })
                        PickerOption(value: DecodeBackend::Cuda, label: tr! { "zh-Hans" => "CUDA / NVDEC", "en" => "CUDA / NVDEC" })
                    } => app.set_decode_backend(app.preferences.decode_backend)
                } else {
                    Picker(id: decode_backend, label: tr! { "zh-Hans" => "解码后端", "en" => "Decode backend" }, selected: app.preferences.decode_backend, style: menu) {
                        PickerOption(value: DecodeBackend::Auto, label: tr! { "zh-Hans" => "自动", "en" => "Auto" })
                        PickerOption(value: DecodeBackend::Software, label: tr! { "zh-Hans" => "软件解码", "en" => "Software" })
                    } => app.set_decode_backend(app.preferences.decode_backend)
                }
                Picker(id: renderer_backend, label: tr! { "zh-Hans" => "渲染后端", "en" => "Renderer backend" }, selected: app.preferences.renderer_backend, style: menu) => app.set_renderer_backend(app.preferences.renderer_backend)
                if app.preferences.has_gpu_adapters {
                    Picker(id: gpu_adapter, label: tr! { "zh-Hans" => "渲染显卡", "en" => "GPU adapter" }, items: app.preferences.gpu_adapters, key: id, item_label: name, selected: app.preferences.gpu_adapter, style: menu) => app.set_gpu_adapter(app.preferences.gpu_adapter)
                }
                Picker(id: hdr_output, label: tr! { "zh-Hans" => "HDR 输出", "en" => "HDR output" }, selected: app.preferences.hdr_output, style: menu) => app.set_hdr_output(app.preferences.hdr_output)
                Switch(id: screenshot_with_danmaku, label: tr! { "zh-Hans" => "截图包含弹幕", "en" => "Include danmaku in screenshots" }, checked: app.preferences.screenshot_with_danmaku, style: switch) => app.set_preference("screenshot_with_danmaku", app.preferences.screenshot_with_danmaku)
            }
            if !app.preferences.is_web {
                Section(title: tr! { "zh-Hans" => "网络与缓冲", "en" => "Network and Buffers" }) {
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "HTTP 代理", "en" => "HTTP proxy" }, style: body)
                        Spacer
                        TextInput(id: http_proxy, label: tr! { "zh-Hans" => "HTTP 代理", "en" => "HTTP proxy" }, label_hidden: true, value: draft.http_proxy, prompt: tr! { "zh-Hans" => "http://127.0.0.1:7890", "en" => "http://127.0.0.1:7890" }) => app.set_http_proxy(draft.http_proxy)
                        Button(id: http_proxy_save, label: tr! { "zh-Hans" => "保存", "en" => "Save" }) => app.set_http_proxy(draft.http_proxy)
                        if app.preferences.http_proxy != "" {
                            Button(id: http_proxy_clear, label: tr! { "zh-Hans" => "清空", "en" => "Clear" }, prominence: plain) => app.set_http_proxy("")
                        }
                    }
                    NumberInput(id: http_read_ahead, label: tr! { "zh-Hans" => "预读缓冲 (MB)", "en" => "Read-ahead buffer (MB)" }, current: app.preferences.http_read_ahead_mb, min: 0, max: 256, step: 1, precision: 0) => app.set_http_buffers(app.preferences.http_read_ahead_mb, app.preferences.http_back_buffer_mb)
                    NumberInput(id: http_back_buffer, label: tr! { "zh-Hans" => "回退缓冲 (MB)", "en" => "Back buffer (MB)" }, current: app.preferences.http_back_buffer_mb, min: 0, max: 512, step: 1, precision: 0) => app.set_http_buffers(app.preferences.http_read_ahead_mb, app.preferences.http_back_buffer_mb)
                }
            }
            Section(title: tr! { "zh-Hans" => "诊断", "en" => "Diagnostics" }) {
                Row(gap: 12, align: center) {
                    Text(content: tr! { "zh-Hans" => "诊断日志", "en" => "Diagnostics log" }, style: body)
                    Spacer
                    Button(id: export_diagnostics, label: tr! { "zh-Hans" => "导出", "en" => "Export" }) => app.export_diagnostics()
                }
            }
            plugin_settings_sections(app: app, page: SettingsPage::Player)
        }
    }
}
#[cfg(feature = "bern-module-danmaku")]
#[component]
pub fn settings_danmaku(app: erika::Client, #[session] draft: SettingsDraft) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Danmaku)
            Watch(value: app.danmaku_settings.font_family) => draft.danmaku_font_family.set(app.danmaku_settings.font_family)
            Section(title: tr! { "zh-Hans" => "显示", "en" => "Display" }) {
                Switch(id: show_danmaku, label: tr! { "zh-Hans" => "显示弹幕", "en" => "Show danmaku" }, checked: app.preferences.show_danmaku, style: switch) => app.set_preference("show_danmaku", app.preferences.show_danmaku)
                if app.has_danmaku_engines {
                    Picker(id: danmaku_engine_picker, label: tr! { "zh-Hans" => "弹幕引擎", "en" => "Danmaku Engine" }, items: app.danmaku_engines, key: id, item_label: name, selected: app.danmaku_engine, style: menu) => app.set_danmaku_engine(app.danmaku_engine)
                }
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
                Row(gap: 12, align: center) {
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "随机染色", "en" => "Random colors" }, style: body)
                        Text(content: tr! { "zh-Hans" => "忽略弹幕原始颜色，按发送弹幕预设色随机分配", "en" => "Ignore each comment's own color and give it one of the sending palette's" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: random_colors, label: tr! { "zh-Hans" => "随机染色", "en" => "Random colors" }, label_hidden: true, checked: app.danmaku_settings.random_colors, style: switch) => app.set_danmaku_switch("random_colors", app.danmaku_settings.random_colors)
                }
            }
            Section(title: tr! { "zh-Hans" => "外观", "en" => "Appearance" }) {
                NumberInput(id: danmaku_outline_width, label: tr! { "zh-Hans" => "描边宽度", "en" => "Outline width" }, current: app.danmaku_settings.outline_width, min: 0, max: 6, step: 0.5, precision: 1) => app.set_danmaku_number("outline_width", app.danmaku_settings.outline_width)
                Picker(id: danmaku_shadow_style, label: tr! { "zh-Hans" => "阴影样式", "en" => "Shadow style" }, selected: app.danmaku_settings.shadow_style, style: segmented) => app.set_danmaku_shadow_style(app.danmaku_settings.shadow_style)
                NumberInput(id: danmaku_shadow_offset, label: tr! { "zh-Hans" => "阴影偏移", "en" => "Shadow offset" }, current: app.danmaku_settings.shadow_offset, min: 0, max: 6, step: 0.5, precision: 1) => app.set_danmaku_number("shadow_offset", app.danmaku_settings.shadow_offset)
                NumberInput(id: danmaku_track_gap, label: tr! { "zh-Hans" => "轨道间距", "en" => "Track gap" }, current: app.danmaku_settings.track_gap_ratio, min: 0, max: 1, step: 0.05, precision: 2) => app.set_danmaku_number("track_gap_ratio", app.danmaku_settings.track_gap_ratio)
            }
            Section(title: tr! { "zh-Hans" => "字体", "en" => "Font" }) {
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "字体名称", "en" => "Font family" }, style: body)
                    Spacer
                    TextInput(id: danmaku_font_family, label: tr! { "zh-Hans" => "字体名称", "en" => "Font family" }, label_hidden: true, value: draft.danmaku_font_family, prompt: tr! { "zh-Hans" => "PingFang SC", "en" => "PingFang SC" }) => app.set_danmaku_font(draft.danmaku_font_family)
                    Button(id: danmaku_font_save, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }) => app.set_danmaku_font(draft.danmaku_font_family)
                }
                if !window.tv {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "字体文件", "en" => "Font file" }, style: body)
                        Spacer
                        if app.danmaku_settings.font_file != "" {
                            Text(content: app.danmaku_settings.font_file, style: caption, emphasis: secondary, lines: 1)
                        }
                        Button(id: danmaku_font_file, label: tr! { "zh-Hans" => "选择…", "en" => "Choose…" }, pick: draft.danmaku_font_file, files: ".ttf .otf .ttc") => app.attach_danmaku_font(draft.danmaku_font_file)
                    }
                }
                if app.danmaku_settings.font_family != "" || app.danmaku_settings.font_file != "" {
                    Row(gap: 12, align: center) {
                        Spacer
                        Button(id: danmaku_font_clear, label: tr! { "zh-Hans" => "清除字体", "en" => "Clear font" }, prominence: plain) => app.clear_danmaku_font()
                    }
                }
            }
            Section(title: tr! { "zh-Hans" => "排版与数量上限", "en" => "Layout and Limits" }) {
                Switch(id: danmaku_allow_stacking, label: tr! { "zh-Hans" => "允许堆叠", "en" => "Allow stacking" }, checked: app.danmaku_settings.allow_stacking, style: switch) => app.set_danmaku_switch("allow_stacking", app.danmaku_settings.allow_stacking)
                Switch(id: danmaku_allow_scroll_overwrite, label: tr! { "zh-Hans" => "允许滚动弹幕覆盖", "en" => "Allow scrolling overwrite" }, checked: app.danmaku_settings.allow_scroll_overwrite, style: switch) => app.set_danmaku_switch("allow_scroll_overwrite", app.danmaku_settings.allow_scroll_overwrite)
                NumberInput(id: danmaku_max_quantity, label: tr! { "zh-Hans" => "同屏数量上限", "en" => "Max on-screen count" }, current: app.danmaku_settings.max_quantity, min: 0, max: 1000, step: 10, precision: 0) => app.set_danmaku_limits(app.danmaku_settings.max_quantity, app.danmaku_settings.max_lines_per_mode)
                NumberInput(id: danmaku_max_lines, label: tr! { "zh-Hans" => "每模式最大行数", "en" => "Max lines per mode" }, current: app.danmaku_settings.max_lines_per_mode, min: 0, max: 100, step: 1, precision: 0) => app.set_danmaku_limits(app.danmaku_settings.max_quantity, app.danmaku_settings.max_lines_per_mode)
            }
            Section(title: tr! { "zh-Hans" => "屏蔽词", "en" => "Block Words" }) {
                Row(gap: 8, align: center) {
                    TextInput(id: danmaku_block_word_input, label: tr! { "zh-Hans" => "屏蔽词", "en" => "Block word" }, label_hidden: true, value: draft.danmaku_block_word, prompt: tr! { "zh-Hans" => "关键词", "en" => "Keyword" }, submit: clear) => app.add_danmaku_block_word(draft.danmaku_block_word)
                    Button(id: danmaku_block_word_add, label: tr! { "zh-Hans" => "添加", "en" => "Add" }, clears: draft.danmaku_block_word) => app.add_danmaku_block_word(draft.danmaku_block_word)
                }
                if app.danmaku_settings.has_block_words {
                    ForEach(items: app.danmaku_settings.block_words, key: word) |item| {
                        Row(gap: 12, align: center) {
                            Text(content: item.word, style: body, lines: 1)
                            Spacer
                            IconButton(id: remove_danmaku_block_word, icon: "trash", label: tr! { "zh-Hans" => "移除", "en" => "Remove" }, prominence: plain) => app.remove_danmaku_block_word(item.word)
                        }
                    }
                }
            }
            Section(title: tr! { "zh-Hans" => "来源", "en" => "Sources" }) {
                Switch(id: auto_match, label: tr! { "zh-Hans" => "弹弹play 自动匹配", "en" => "Automatically match with Dandanplay" }, checked: app.preferences.auto_match, style: switch) => app.set_preference("auto_match", app.preferences.auto_match)
                Switch(id: load_danmaku_before_play, label: tr! { "zh-Hans" => "播放前加载弹幕", "en" => "Load danmaku before playback" }, checked: app.preferences.load_danmaku_before_play, style: switch) => app.set_preference("load_danmaku_before_play", app.preferences.load_danmaku_before_play)
                // A television has no files to mount.
                if !window.tv {
                    Row(gap: 12, align: center) {
                        Column(gap: 1) {
                            Text(content: tr! { "zh-Hans" => "本地弹幕文件", "en" => "Local danmaku file" }, style: body)
                            Text(content: tr! { "zh-Hans" => "xml / json", "en" => "xml / json" }, style: caption, emphasis: secondary)
                        }
                        Spacer
                        Button(id: mount_danmaku, label: tr! { "zh-Hans" => "挂载…", "en" => "Mount…" }, pick: draft.danmaku_file, files: ".xml .json") => app.mount_danmaku(draft.danmaku_file)
                    }
                }
            }
            plugin_settings_sections(app: app, page: SettingsPage::Danmaku)
        }
    }
}
#[component]
pub fn settings_library(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Library)
            Section {
                Switch(id: merge_seasons, label: tr! { "zh-Hans" => "合并同系列多季番剧", "en" => "Merge seasons of the same series" }, checked: app.preferences.merge_seasons, style: switch) => app.set_preference("merge_seasons", app.preferences.merge_seasons)
                Switch(id: library_sources_only, label: tr! { "zh-Hans" => "仅显示来源", "en" => "Sources only" }, checked: app.preferences.library_sources_only, style: switch) => app.set_preference("library_sources_only", app.preferences.library_sources_only)
                Switch(id: sync_storage, label: tr! { "zh-Hans" => "同步与存储", "en" => "Sync and storage" }, checked: app.preferences.sync_storage, style: switch) => app.set_preference("sync_storage", app.preferences.sync_storage)
            }
            plugin_settings_sections(app: app, page: SettingsPage::Library)
        }
    }
}

/// New Shows: where the season's list comes from.
#[cfg(feature = "bern-module-anime")]
#[component]
pub fn settings_anime(anime: anime::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, variant: settings_form, appear: settings_page_in) {
            Section {
                if anime.can_choose_season_source {
                    Picker(id: season_source, label: tr! { "zh-Hans" => "新番数据源", "en" => "New Shows source" }, selected: anime.season_source, style: menu) => anime.set_season_source(anime.season_source)
                    Text(content: tr! { "zh-Hans" => "切换后立即刷新新番，并记住你的选择。所选来源不可用时会自动回退。", "en" => "Refreshes New Shows immediately and remembers your choice. Falls back automatically if the selected source is unavailable." }, style: caption, emphasis: secondary)
                } else {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "新番数据源", "en" => "New Shows source" })
                        Spacer
                        if anime.signed_in {
                            Text(content: anime.season_source, emphasis: secondary)
                        } else {
                            Text(content: tr! { "zh-Hans" => "公共数据", "en" => "Public catalogue" }, emphasis: secondary)
                        }
                    }
                    Text(content: tr! { "zh-Hans" => "同时登录弹弹play和 Bangumi 后可切换；只登录一个账号时自动使用该账号的数据源。", "en" => "Sign in to both dandanplay and Bangumi to choose. With one account, its source is used automatically." }, style: caption, emphasis: secondary)
                }
            }
        }
    }
}

/// 「设置 › 画质增强」: default upscaler & filter selection, hardware-detected
/// capabilities summary, and entry to Picture plugins.
#[cfg(feature = "bern-module-enhance")]
#[component]
pub fn settings_enhance(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.enhance) => app.visit_settings_page(SettingsPage::Enhance)
            Section(title: tr! { "zh-Hans" => "默认", "en" => "Defaults" }) {
                Picker(id: default_enhancement, label: tr! { "zh-Hans" => "默认超分辨率", "en" => "Default upscaling" }, items: app.player.enhancements, key: id, item_label: picker_name, selected: app.player.enhancement, style: menu) => app.set_enhancement(app.player.enhancement)
                if app.player.filter_supports_custom {
                    Picker(id: default_filter, label: tr! { "zh-Hans" => "默认画面滤镜", "en" => "Default picture filter" }, items: app.player.filters, key: id, item_label: picker_name, selected: app.player.filter, style: menu) => app.set_filter(app.player.filter)
                }
            }
            if app.player.enhancement_capabilities != "" || (app.player.enhancement_status.active && app.player.enhancement_status.telemetry != "") {
                Section(title: tr! { "zh-Hans" => "已检测能力", "en" => "Detected Capabilities" }) {
                    if app.player.enhancement_capabilities != "" {
                        Row(gap: 12, align: center) {
                            Text(content: tr! { "zh-Hans" => "内置超分", "en" => "Built-in upscalers" }, style: body)
                            Spacer
                            Text(content: app.player.enhancement_capabilities, style: body, emphasis: secondary, lines: 2)
                        }
                    }
                    if app.player.enhancement_status.active && app.player.enhancement_status.telemetry != "" {
                        Row(gap: 12, align: center) {
                            Text(content: tr! { "zh-Hans" => "当前加速", "en" => "Active acceleration" }, style: body)
                            Spacer
                            Text(content: app.player.enhancement_status.telemetry, style: body, emphasis: secondary, lines: 1)
                        }
                    }
                }
            }
            if app.features.plugins && (app.player.enhancement_supports_custom || app.player.filter_supports_custom) {
                Section(title: tr! { "zh-Hans" => "扩展", "en" => "Extensions" }) {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "已启用画面插件", "en" => "Enabled picture plugins" }, style: body)
                        Spacer
                        Text(content: tr! { "zh-Hans" => "{count} 个", "en" => "{count}"; count: app.player.picture_plugin_count }, style: body, emphasis: secondary)
                    }
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "模型与滤镜插件", "en" => "Model and filter plugins" }, style: body)
                        Spacer
                        Button(id: enhance_open_plugins, label: tr! { "zh-Hans" => "插件市场", "en" => "Marketplace" }, prominence: plain) => app.open_picture_plugins()
                    }
                }
            }
            plugin_settings_sections(app: app, page: SettingsPage::Enhance)
        }
    }
}

/// 「设置 › 下载」: storage sync toggle and plugin sections targeting Downloads.
#[cfg(feature = "bern-module-downloads")]
#[component]
pub fn settings_downloads(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, variant: settings_form, appear: settings_page_in) {
            Watch(value: app.features.downloads) => app.visit_settings_page(SettingsPage::Downloads)
            Section {
                Switch(id: downloads_sync_storage, label: tr! { "zh-Hans" => "同步与存储", "en" => "Sync and storage" }, checked: app.preferences.sync_storage, style: switch) => app.set_preference("sync_storage", app.preferences.sync_storage)
            }
            plugin_settings_sections(app: app, page: SettingsPage::Downloads)
        }
    }
}

#[component]
pub fn settings_module_placeholder(app: erika::Client) -> impl View {
    ui! {
        Form(variant: settings_form, appear: settings_page_in) {
            Section {
                Row(gap: 12, align: center) {
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "这一节的设置", "en" => "Settings for this section" }, style: body)
                        Text(content: tr! { "zh-Hans" => "模块开启后才会出现在这里", "en" => "Shown when its module is enabled" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Text(content: tr! { "zh-Hans" => "示意", "en" => "Preview" }, style: body, emphasis: secondary)
                }
                Switch(id: sync_storage, label: tr! { "zh-Hans" => "同步与存储", "en" => "Sync and storage" }, checked: app.preferences.sync_storage, style: switch) => app.set_preference("sync_storage", app.preferences.sync_storage)
            }
        }
    }
}
/// Each module's symbol sits on a neutral grey tile: the design keeps the
/// accent off list icons (10.9).
#[component]
pub fn settings_optional(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" }, variant: settings_form, appear: settings_page_in) {
            Section(title: tr! { "zh-Hans" => "观看", "en" => "Watching" }, footer: tr! { "zh-Hans" => "关掉的功能不显示，也不占资源。", "en" => "Disabled features disappear and use no resources." }) {
                if build.modules.danmaku { settings_danmaku_module(app: app) }
                if build.modules.enhance { settings_enhance_module(app: app) }
            }
            Section(title: tr! { "zh-Hans" => "内容", "en" => "Content" }) {
                if build.modules.account {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "账号", "en" => "Account" }, icon: "person.crop.circle", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "账号", "en" => "Account" }, style: body)
                        Text(content: tr! { "zh-Hans" => "弹弹play 登录与识别服务器", "en" => "Dandanplay sign-in and recognition server" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_account, label: tr! { "zh-Hans" => "账号", "en" => "Account" }, checked: app.features.account, style: switch, label_hidden: true) => app.set_module("account", app.features.account)
                }
                }
                if build.modules.library {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, icon: "film.stack", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, style: body)
                        Text(content: tr! { "zh-Hans" => "扫描文件夹，识别番剧与封面", "en" => "Scan folders, recognize shows and posters" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_library, label: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, checked: app.features.library, style: switch, label_hidden: true) => app.set_module("library", app.features.library)
                }
                }
                if build.modules.anime {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, icon: "calendar", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, style: body)
                        Text(content: tr! { "zh-Hans" => "今日更新、新番表", "en" => "Airing today and calendar" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_anime, label: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, checked: app.features.anime, style: switch, label_hidden: true) => app.set_module("anime", app.features.anime)
                }
                }
                if build.modules.sync {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, icon: "arrow.triangle.2.circlepath", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, style: body)
                        Text(content: tr! { "zh-Hans" => "弹弹play / Bangumi 同步 · 需要账号及媒体库或新番", "en" => "Dandanplay / Bangumi · requires Account and Library or New Shows" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_sync, label: tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" }, checked: app.features.sync, style: switch, label_hidden: true) => app.set_module("sync", app.features.sync)
                }
                }
            }
            Section(title: tr! { "zh-Hans" => "连接", "en" => "Connections" }) {
                if build.modules.sources {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, icon: "server.rack", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, style: body)
                        Text(content: tr! { "zh-Hans" => "Jellyfin、Emby、WebDAV、SMB · 需要媒体库", "en" => "Jellyfin, Emby, WebDAV, SMB · requires Library" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_sources, label: tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" }, checked: app.features.sources, style: switch, label_hidden: true) => app.set_module("sources", app.features.sources)
                }
                }
                if build.modules.remote {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, icon: "wifi", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, style: body)
                        Text(content: tr! { "zh-Hans" => "局域网共享、远程访问 · 需要媒体库", "en" => "Sharing and remote access · requires Library" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_remote, label: tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" }, checked: app.features.remote, style: switch, label_hidden: true) => app.set_module("remote", app.features.remote)
                }
                }
                if build.modules.downloads && !app.downloads_hidden {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, icon: "arrow.down.circle", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, style: body)
                        Text(content: tr! { "zh-Hans" => "种子与磁力链接", "en" => "Torrents and magnet links" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_downloads, label: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, checked: app.features.downloads, style: switch, label_hidden: true) => app.set_module("downloads", app.features.downloads)
                }
                }
            }
            Section(title: tr! { "zh-Hans" => "扩展", "en" => "Extensions" }) {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, icon: "puzzlepiece.extension", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, style: body)
                        Text(content: tr! { "zh-Hans" => "插件市场与已安装的插件", "en" => "Plugin marketplace and installed plugins" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_plugins, label: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, checked: app.features.plugins, style: switch, label_hidden: true) => app.set_module("plugins", app.features.plugins)
                }
                if app.chat.available {
                Row(gap: 12, align: center) {
                    Stack(width: 28, height: 28) {
                        Canvas {
                            Shape(kind: rounded, corner: 7, fill: fill.strong)
                        }
                        Label(title: tr! { "zh-Hans" => "助手", "en" => "Assistant" }, icon: "erika-ui/assets/assistant.svg", style: body, display: icon)
                    }
                    Column(gap: 1) {
                        Text(content: tr! { "zh-Hans" => "助手", "en" => "Assistant" }, style: body)
                        Text(content: tr! { "zh-Hans" => "内置对话与快捷提问", "en" => "Built-in chat and quick questions" }, style: caption, emphasis: secondary)
                    }
                    Spacer
                    Switch(id: feature_assistant, label: tr! { "zh-Hans" => "助手", "en" => "Assistant" }, checked: app.features.assistant, style: switch, label_hidden: true) => app.set_module("assistant", app.features.assistant)
                }
                }
            }
        }
    }
}
/// The danmaku module's row, in both layouts of the optional features.
#[cfg(feature = "bern-module-danmaku")]
#[component]
pub fn settings_danmaku_module(app: erika::Client) -> impl View {
    ui! {
        Row(gap: 12, align: center) {
            Stack(width: 28, height: 28) {
                Canvas {
                    Shape(kind: rounded, corner: 7, fill: fill.strong)
                }
                Label(title: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, icon: "text.bubble", style: body, display: icon)
            }
            Column(gap: 1) {
                Text(content: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, style: body)
                Text(content: tr! { "zh-Hans" => "弹弹play 匹配与渲染、发送弹幕", "en" => "Match, render and send danmaku" }, style: caption, emphasis: secondary)
            }
            Spacer
            Switch(id: feature_danmaku, label: tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" }, checked: app.features.danmaku, style: switch, label_hidden: true) => app.set_module("danmaku", app.features.danmaku)
        }
    }
}
/// The upscaling module's row, in both layouts of the optional features.
#[cfg(feature = "bern-module-enhance")]
#[component]
pub fn settings_enhance_module(app: erika::Client) -> impl View {
    ui! {
        Row(gap: 12, align: center) {
            Stack(width: 28, height: 28) {
                Canvas {
                    Shape(kind: rounded, corner: 7, fill: fill.strong)
                }
                Label(title: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, icon: "sparkles", style: body, display: icon)
            }
            Column(gap: 1) {
                Text(content: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, style: body)
                Text(content: tr! { "zh-Hans" => "超分辨率与画面滤镜", "en" => "Upscaling and picture filters" }, style: caption, emphasis: secondary)
            }
            Spacer
            Switch(id: feature_enhance, label: tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" }, checked: app.features.enhance, style: switch, label_hidden: true) => app.set_module("enhance", app.features.enhance)
        }
    }
}
/// 「设置 › 快捷键」: every shortcut, which a press of its button and then
/// of the new keys changes. Keys another action has are refused with a
/// notice; a changed shortcut offers its default back. The menu bar's own
/// actions show only where the menu bar does.
#[component]
pub fn settings_keys(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" }, variant: settings_form, appear: settings_page_in) {
            Section(title: tr! { "zh-Hans" => "播放", "en" => "Playback" }) {
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "播放 / 暂停", "en" => "Play / Pause" }, style: body)
                    Spacer
                    if app.keys.play_pause != app.default_keys.play_pause {
                        IconButton(id: key_play_pause_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::PlayPause)
                    }
                    ShortcutInput(id: key_play_pause, label: tr! { "zh-Hans" => "播放 / 暂停", "en" => "Play / Pause" }, label_hidden: true, current: app.keys.play_pause) => app.set_shortcut(KeyAction::PlayPause, app.keys.play_pause)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }, style: body)
                    Spacer
                    if app.keys.seek_back != app.default_keys.seek_back {
                        IconButton(id: key_seek_back_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SeekBack)
                    }
                    ShortcutInput(id: key_seek_back, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 seconds" }, label_hidden: true, current: app.keys.seek_back) => app.set_shortcut(KeyAction::SeekBack, app.keys.seek_back)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }, style: body)
                    Spacer
                    if app.keys.seek_forward != app.default_keys.seek_forward {
                        IconButton(id: key_seek_forward_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SeekForward)
                    }
                    ShortcutInput(id: key_seek_forward, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 seconds" }, label_hidden: true, current: app.keys.seek_forward) => app.set_shortcut(KeyAction::SeekForward, app.keys.seek_forward)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "全屏", "en" => "Full screen" }, style: body)
                    Spacer
                    if app.keys.fullscreen != app.default_keys.fullscreen {
                        IconButton(id: key_fullscreen_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Fullscreen)
                    }
                    ShortcutInput(id: key_fullscreen, label: tr! { "zh-Hans" => "全屏", "en" => "Full screen" }, label_hidden: true, current: app.keys.fullscreen) => app.set_shortcut(KeyAction::Fullscreen, app.keys.fullscreen)
                }
                if build.modules.danmaku && app.features.danmaku {
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "开关弹幕", "en" => "Show or hide danmaku" }, style: body)
                        Spacer
                        if app.keys.toggle_danmaku != app.default_keys.toggle_danmaku {
                            IconButton(id: key_toggle_danmaku_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::ToggleDanmaku)
                        }
                        ShortcutInput(id: key_toggle_danmaku, label: tr! { "zh-Hans" => "开关弹幕", "en" => "Show or hide danmaku" }, label_hidden: true, current: app.keys.toggle_danmaku) => app.set_shortcut(KeyAction::ToggleDanmaku, app.keys.toggle_danmaku)
                    }
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, style: body)
                    Spacer
                    if app.keys.screenshot != app.default_keys.screenshot {
                        IconButton(id: key_screenshot_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Screenshot)
                    }
                    ShortcutInput(id: key_screenshot, label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, label_hidden: true, current: app.keys.screenshot) => app.set_shortcut(KeyAction::Screenshot, app.keys.screenshot)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "静音", "en" => "Mute" }, style: body)
                    Spacer
                    if app.keys.mute != app.default_keys.mute {
                        IconButton(id: key_mute_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Mute)
                    }
                    ShortcutInput(id: key_mute, label: tr! { "zh-Hans" => "静音", "en" => "Mute" }, label_hidden: true, current: app.keys.mute) => app.set_shortcut(KeyAction::Mute, app.keys.mute)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }, style: body)
                    Spacer
                    if app.keys.toggle_debug_hud != app.default_keys.toggle_debug_hud {
                        IconButton(id: key_toggle_debug_hud_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::ToggleDebugHud)
                    }
                    ShortcutInput(id: key_toggle_debug_hud, label: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }, label_hidden: true, current: app.keys.toggle_debug_hud) => app.set_shortcut(KeyAction::ToggleDebugHud, app.keys.toggle_debug_hud)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "减速", "en" => "Slower" }, style: body)
                    Spacer
                    if app.keys.speed_down != app.default_keys.speed_down {
                        IconButton(id: key_speed_down_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SpeedDown)
                    }
                    ShortcutInput(id: key_speed_down, label: tr! { "zh-Hans" => "减速", "en" => "Slower" }, label_hidden: true, current: app.keys.speed_down) => app.set_shortcut(KeyAction::SpeedDown, app.keys.speed_down)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "加速", "en" => "Faster" }, style: body)
                    Spacer
                    if app.keys.speed_up != app.default_keys.speed_up {
                        IconButton(id: key_speed_up_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SpeedUp)
                    }
                    ShortcutInput(id: key_speed_up, label: tr! { "zh-Hans" => "加速", "en" => "Faster" }, label_hidden: true, current: app.keys.speed_up) => app.set_shortcut(KeyAction::SpeedUp, app.keys.speed_up)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "恢复原速", "en" => "Reset speed" }, style: body)
                    Spacer
                    if app.keys.speed_reset != app.default_keys.speed_reset {
                        IconButton(id: key_speed_reset_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SpeedReset)
                    }
                    ShortcutInput(id: key_speed_reset, label: tr! { "zh-Hans" => "恢复原速", "en" => "Reset speed" }, label_hidden: true, current: app.keys.speed_reset) => app.set_shortcut(KeyAction::SpeedReset, app.keys.speed_reset)
                }
            }
            Section(title: tr! { "zh-Hans" => "通用", "en" => "General" }) {
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "打开文件", "en" => "Open file" }, style: body)
                    Spacer
                    if app.keys.open_file != app.default_keys.open_file {
                        IconButton(id: key_open_file_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::OpenFile)
                    }
                    ShortcutInput(id: key_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open file" }, label_hidden: true, current: app.keys.open_file) => app.set_shortcut(KeyAction::OpenFile, app.keys.open_file)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "搜索", "en" => "Search" }, style: body)
                    Spacer
                    if app.keys.search != app.default_keys.search {
                        IconButton(id: key_search_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Search)
                    }
                    ShortcutInput(id: key_search, label: tr! { "zh-Hans" => "搜索", "en" => "Search" }, label_hidden: true, current: app.keys.search) => app.set_shortcut(KeyAction::Search, app.keys.search)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "设置", "en" => "Settings" }, style: body)
                    Spacer
                    if app.keys.settings != app.default_keys.settings {
                        IconButton(id: key_settings_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Settings)
                    }
                    ShortcutInput(id: key_settings, label: tr! { "zh-Hans" => "设置", "en" => "Settings" }, label_hidden: true, current: app.keys.settings) => app.set_shortcut(KeyAction::Settings, app.keys.settings)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "返回 / 关闭", "en" => "Back / close" }, style: body)
                    Spacer
                    if app.keys.back != app.default_keys.back {
                        IconButton(id: key_back_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Back)
                    }
                    ShortcutInput(id: key_back, label: tr! { "zh-Hans" => "返回 / 关闭", "en" => "Back / close" }, label_hidden: true, current: app.keys.back) => app.set_shortcut(KeyAction::Back, app.keys.back)
                }
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "确认", "en" => "Confirm" }, style: body)
                    Spacer
                    if app.keys.confirm != app.default_keys.confirm {
                        IconButton(id: key_confirm_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::Confirm)
                    }
                    ShortcutInput(id: key_confirm, label: tr! { "zh-Hans" => "确认", "en" => "Confirm" }, label_hidden: true, current: app.keys.confirm) => app.set_shortcut(KeyAction::Confirm, app.keys.confirm)
                }
            }
            if build.modules.library && app.features.library {
                Section(title: tr! { "zh-Hans" => "媒体库", "en" => "Library" }) {
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "缩小海报", "en" => "Smaller posters" }, style: body)
                        Spacer
                        if app.keys.smaller_posters != app.default_keys.smaller_posters {
                            IconButton(id: key_smaller_posters_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::SmallerPosters)
                        }
                        ShortcutInput(id: key_smaller_posters, label: tr! { "zh-Hans" => "缩小海报", "en" => "Smaller posters" }, label_hidden: true, current: app.keys.smaller_posters) => app.set_shortcut(KeyAction::SmallerPosters, app.keys.smaller_posters)
                    }
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "放大海报", "en" => "Larger posters" }, style: body)
                        Spacer
                        if app.keys.larger_posters != app.default_keys.larger_posters {
                            IconButton(id: key_larger_posters_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::LargerPosters)
                        }
                        ShortcutInput(id: key_larger_posters, label: tr! { "zh-Hans" => "放大海报", "en" => "Larger posters" }, label_hidden: true, current: app.keys.larger_posters) => app.set_shortcut(KeyAction::LargerPosters, app.keys.larger_posters)
                    }
                }
            }
            // Only the menu bar has these, and only the Mac shows it.
            if window.menu_bar {
                Section(title: tr! { "zh-Hans" => "菜单栏", "en" => "Menu Bar" }, footer: tr! { "zh-Hans" => "这些操作只在菜单栏中，没有界面上的按钮。", "en" => "These are in the menu bar only, with no button in the window." }) {
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "打开文件夹", "en" => "Open folder" }, style: body)
                        Spacer
                        if app.keys.open_folder != app.default_keys.open_folder {
                            IconButton(id: key_open_folder_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::OpenFolder)
                        }
                        ShortcutInput(id: key_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open folder" }, label_hidden: true, current: app.keys.open_folder) => app.set_shortcut(KeyAction::OpenFolder, app.keys.open_folder)
                    }
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "打开链接", "en" => "Open link" }, style: body)
                        Spacer
                        if app.keys.open_link != app.default_keys.open_link {
                            IconButton(id: key_open_link_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::OpenLink)
                        }
                        ShortcutInput(id: key_open_link, label: tr! { "zh-Hans" => "打开链接", "en" => "Open link" }, label_hidden: true, current: app.keys.open_link) => app.set_shortcut(KeyAction::OpenLink, app.keys.open_link)
                    }
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, style: body)
                        Spacer
                        if app.keys.previous_episode != app.default_keys.previous_episode {
                            IconButton(id: key_previous_episode_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::PreviousEpisode)
                        }
                        ShortcutInput(id: key_previous_episode, label: tr! { "zh-Hans" => "上一集", "en" => "Previous episode" }, label_hidden: true, current: app.keys.previous_episode) => app.set_shortcut(KeyAction::PreviousEpisode, app.keys.previous_episode)
                    }
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, style: body)
                        Spacer
                        if app.keys.next_episode != app.default_keys.next_episode {
                            IconButton(id: key_next_episode_default, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "恢复默认", "en" => "Restore default" }, prominence: plain) => app.reset_shortcut(KeyAction::NextEpisode)
                        }
                        ShortcutInput(id: key_next_episode, label: tr! { "zh-Hans" => "下一集", "en" => "Next episode" }, label_hidden: true, current: app.keys.next_episode) => app.set_shortcut(KeyAction::NextEpisode, app.keys.next_episode)
                    }
                }
            }
            Section {
                Row(gap: 12, align: center) {
                    Text(content: tr! { "zh-Hans" => "点按快捷键，再按下新的组合键；Esc 取消，⌫ 清除。已被其他操作使用的组合不会生效。", "en" => "Click a shortcut, then press the new keys; Esc cancels and ⌫ clears it. Keys another action uses are not taken." }, style: caption, emphasis: secondary)
                    Spacer
                    Button(id: keys_defaults, label: tr! { "zh-Hans" => "全部恢复默认", "en" => "Restore All Defaults" }, enabled: app.keys_changed) => app.reset_shortcuts()
                }
            }
        }
    }
}
#[bern::session]
pub struct LogsDraft {
    pub log_keyword: String,
    #[initial(true)]
    pub log_auto_scroll: bool,
    pub log_export_path: String,
}

#[component]
pub fn settings_logs(app: erika::Client, #[session] draft: LogsDraft) -> impl View {
    ui! {
        Column(gap: 0, appear: settings_page_in) {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Logs)
            if window.compact {
                Row(gap: 0, padding_x: 16, height: 44, align: bottom) {
                    Text(content: tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" }, style: large_title, line_height: 36)
                }
            }
            Column(gap: 10, padding_x: if window.compact { 16.0 } else { 24.0 }, padding_y: if window.compact { 12.0 } else { 18.0 }) {
                Row(gap: 8, align: center) {
                    Picker(id: runtime_log_level, label: tr! { "zh-Hans" => "级别", "en" => "Level" }, selected: app.runtime_log_level, style: menu, label_hidden: true) => app.set_runtime_log_level(app.runtime_log_level)
                    TextInput(id: runtime_log_keyword, label: tr! { "zh-Hans" => "筛选", "en" => "Filter" }, label_hidden: true, value: draft.log_keyword, prompt: tr! { "zh-Hans" => "筛选日志", "en" => "Filter logs" })
                }
                Flow(gap: 8) {
                    Switch(id: runtime_log_auto_scroll, label: tr! { "zh-Hans" => "自动滚动", "en" => "Auto-scroll" }, value: draft.log_auto_scroll, style: switch)
                    Spacer
                    Button(id: runtime_log_copy, label: tr! { "zh-Hans" => "复制", "en" => "Copy" }, icon: "square.on.square", prominence: plain) => app.copy_runtime_logs(app.runtime_log_level, draft.log_keyword)
                    if !window.tv {
                        Button(id: runtime_log_export, label: tr! { "zh-Hans" => "导出", "en" => "Export" }, icon: "square.and.arrow.up", prominence: plain, save: draft.log_export_path, suggested_name: tr! { "zh-Hans" => "erika-runtime.log", "en" => "erika-runtime.log" }, files: ".log .txt") => app.export_runtime_logs(draft.log_export_path, app.runtime_log_level, draft.log_keyword)
                    }
                    Button(id: runtime_log_clear, label: tr! { "zh-Hans" => "清空", "en" => "Clear" }, icon: "trash", role: destructive, prominence: plain) => app.clear_runtime_logs()
                }
            }
            Query(id: runtime_logs_query, query: app.runtime_logs(app.runtime_log_level, draft.log_keyword, 500)) |snapshot| {
                if snapshot.empty {
                    Column(gap: 0, padding_x: if window.compact { 16.0 } else { 24.0 }, padding_y: 28, align: center) {
                        Text(content: tr! { "zh-Hans" => "暂无日志", "en" => "No logs" }, emphasis: secondary)
                    }
                } else {
                    ScrollView(open_at: 1, scroll_to: snapshot.latest_seq, scroll_key: if draft.log_auto_scroll { snapshot.latest_seq } else { 0 }, anchor: 1) {
                        Column(gap: 6, padding_x: if window.compact { 16.0 } else { 24.0 }, padding_y: 8) {
                            if snapshot.dropped > 0 {
                                Row(gap: 8, align: center) {
                                    Badge(content: tr! { "zh-Hans" => "已折叠 {count} 条早期日志", "en" => "{count} earlier entries trimmed"; count: snapshot.dropped }, tone: neutral)
                                    Spacer
                                }
                            }
                            ForEach(items: snapshot.entries, key: seq) |entry| {
                                runtime_log_row(app: app, entry: entry)
                            }
                            Canvas(height: 16)
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn runtime_log_row(app: erika::Client, entry: RuntimeLogEntry) -> impl View {
    ui! {
        Stack(variant: settings_card) {
            Canvas {
                Shape(kind: rounded, corner: 12, stroke: control.border, stroke_width: 0.5)
            }
            Column(gap: 4, padding_x: 12, padding_y: 8, align: leading) {
                Row(gap: 8, align: center) {
                    match entry.level {
                        RuntimeLogLevel::Error => { Badge(content: entry.level_label, tone: error) }
                        RuntimeLogLevel::Warn => { Badge(content: entry.level_label, tone: warning) }
                        RuntimeLogLevel::Info => { Badge(content: entry.level_label, tone: accent) }
                        _ => { Badge(content: entry.level_label, tone: neutral) }
                    }
                    Text(content: entry.time, style: code, emphasis: secondary, lines: 1, selectable: true)
                    Text(content: tr! { "zh-Hans" => "{source} · {target}", "en" => "{source} · {target}"; source: entry.source, target: entry.target }, style: code, emphasis: secondary, lines: 1, selectable: true)
                    Spacer
                    IconButton(id: copy_log_line, icon: "square.on.square", label: tr! { "zh-Hans" => "复制该条日志", "en" => "Copy log line" }, prominence: plain) => app.copy_runtime_log_line(entry.raw_line)
                }
                match entry.level {
                    RuntimeLogLevel::Error => {
                        Text(content: entry.message, style: code, color: status.error, lines: 0, selectable: true)
                    }
                    RuntimeLogLevel::Warn => {
                        Text(content: entry.message, style: code, color: status.warning, lines: 0, selectable: true)
                    }
                    RuntimeLogLevel::Info => {
                        Text(content: entry.message, style: code, lines: 0, selectable: true)
                    }
                    _ => {
                        Text(content: entry.message, style: code, emphasis: secondary, lines: 0, selectable: true)
                    }
                }
            }
        }
    }
}

#[component]
pub fn settings_about(app: erika::Client) -> impl View {
    ui! {
        Form(title: tr! { "zh-Hans" => "关于", "en" => "About" }, variant: settings_form, appear: settings_page_in) {
            Section {
                Column(gap: 6, padding_y: 12, align: center) {
                    Row {
                        Spacer
                        if app.app_icon == AppIcon::Skin {
                            Image(source: "design/brand/erika-icon-export/skin/logo/erika-logo-icon-512.png", width: 104, height: 104, label: tr! { "zh-Hans" => "Erika", "en" => "Erika" })
                        } else {
                            Svg(source: "design/brand/erika-icon-animated.svg", static_source: "design/brand/erika-icon-export/logo/erika-logo-icon.svg", width: 104, height: 104, label: tr! { "zh-Hans" => "Erika", "en" => "Erika" })
                        }
                        Spacer
                    }
                    Stack(variant: settings_wordmark) {
                        Image(source: "erika-ui/assets/erika-wordmark.png", height: 72, rendering: template, label: tr! { "zh-Hans" => "ERIKA エリカ", "en" => "ERIKA エリカ" })
                    }
                    Text(content: tr! { "zh-Hans" => "Erika {version}", "en" => "Erika {version}"; version: app.version }, emphasis: secondary)
                }
            }
            Section {
                Row(gap: 12, align: center) {
                    Text(content: tr! { "zh-Hans" => "开源地址", "en" => "Source code" }, style: body)
                    Spacer
                    Button(id: source_code, label: tr! { "zh-Hans" => "GitHub ›", "en" => "GitHub ›" }, prominence: plain) => app.open_url("https://github.com/AimesSoft/liberika")
                }
                if app.external_ai_available {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "对接外部 AI", "en" => "External AI" }, style: body)
                        Spacer
                        Button(id: copy_external_ai_prompt, label: tr! { "zh-Hans" => "复制提示词", "en" => "Copy prompt" }, prominence: plain) => app.copy_external_ai_prompt()
                    }
                }
            }
        }
    }
}
/// What the plugin page holds while the user picks a plugin to import.
#[bern::session]
pub struct PluginsDraft {
    pub folder: MediaSource,
    pub script: MediaSource,
}

/// Draft text input state shared across plugin settings injected into native Settings forms.
#[bern::session]
pub struct PluginSettingsDraft {
    pub editing: String,
    pub text: String,
}

/// Draft inputs for the native LAN assistant interop section in Settings › LAN and Remote.
#[allow(dead_code)]
#[bern::session]
pub struct LanPeersDraft {
    pub device_name: String,
    pub port: String,
    pub custom_token: String,
    pub peer_name: String,
    pub peer_url: String,
    pub peer_token: String,
    pub peer_permissions: LanPeerPermissions,
}

/// Native plugin settings sections seamlessly embedded inside each Settings page's `Form`.
#[component]
pub fn plugin_settings_sections(
    app: erika::Client,
    page: SettingsPage,
    #[session] draft: PluginSettingsDraft,
) -> impl View {
    ui! {
        ForEach(items: app.plugin_settings, key: key) |section| {
            if section.page == page {
                Section(title: section.title) {
                    Watch(value: app.plugin_settings_saved) => draft.editing.set("")
                    ForEach(items: section.entries, key: key) |entry| {
                        match entry.kind {
                            PluginSettingKind::Switch => {
                                Switch(id: plugin_setting_switch, label: entry.label, checked: entry.checked, style: switch) => app.plugin_setting_toggle(entry.plugin_id, entry.id, entry.checked)
                            }
                            PluginSettingKind::Select => {
                                Picker(id: plugin_setting_select, label: entry.label, items: entry.options, key: value, item_label: label, selected: entry.value, style: menu) => app.plugin_setting_select(entry.plugin_id, entry.id, entry.value)
                            }
                            PluginSettingKind::Text => {
                                if draft.editing == entry.key {
                                    Row(gap: 8, align: center) {
                                        Text(content: entry.label, style: body)
                                        Spacer
                                        TextInput(id: plugin_setting_text, label: entry.label, label_hidden: true, value: draft.text, prompt: entry.prompt, submit: clear) => app.plugin_setting_text(entry.plugin_id, entry.id, draft.text)
                                        Button(id: plugin_setting_text_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, clears: draft.text) => app.plugin_setting_text(entry.plugin_id, entry.id, draft.text)
                                        Button(id: plugin_setting_text_cancel, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, prominence: plain, clears: draft.text) => draft.editing.set("")
                                    }
                                } else {
                                    Row(gap: 12, align: center) {
                                        Text(content: entry.label, style: body)
                                        Spacer
                                        if "" != entry.value {
                                            Text(content: entry.value, style: caption, emphasis: secondary, lines: 1)
                                        }
                                        Button(id: plugin_setting_text_edit, label: tr! { "zh-Hans" => "编辑", "en" => "Edit" }, prominence: plain) => draft.editing.set(entry.key)
                                    }
                                }
                            }
                            PluginSettingKind::Secret => {
                                if draft.editing == entry.key {
                                    Row(gap: 8, align: center) {
                                        Text(content: entry.label, style: body)
                                        Spacer
                                        TextInput(id: plugin_setting_secret, label: entry.label, label_hidden: true, value: draft.text, kind: secure, prompt: entry.prompt, submit: clear) => app.plugin_setting_text(entry.plugin_id, entry.id, draft.text)
                                        Button(id: plugin_setting_secret_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, clears: draft.text) => app.plugin_setting_text(entry.plugin_id, entry.id, draft.text)
                                        Button(id: plugin_setting_secret_cancel, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, prominence: plain, clears: draft.text) => draft.editing.set("")
                                    }
                                } else {
                                    Row(gap: 12, align: center) {
                                        Text(content: entry.label, style: body)
                                        Spacer
                                        if "" != entry.value {
                                            Text(content: tr! { "zh-Hans" => "••••••", "en" => "••••••" }, style: caption, emphasis: secondary, lines: 1)
                                        }
                                        Button(id: plugin_setting_secret_edit, label: tr! { "zh-Hans" => "编辑", "en" => "Edit" }, prominence: plain) => draft.editing.set(entry.key)
                                    }
                                }
                            }
                            PluginSettingKind::Action => {
                                Row(gap: 12, align: center) {
                                    Text(content: entry.label, style: body)
                                    Spacer
                                    Button(id: plugin_setting_action, label: tr! { "zh-Hans" => "运行", "en" => "Run" }) => app.plugin_setting_action(entry.plugin_id, entry.id)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Native LAN assistant interop sections and remote-page plugin sections,
/// contributed into `Settings › LAN and Remote` via `Slot(id: settings_remote_extra)`.
#[component]
pub fn settings_remote_lan_peers(
    app: erika::Client,
    #[session] draft: LanPeersDraft,
) -> impl View {
    ui! {
        if app.lan_peers.active || app.features.plugins {
            Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Remote)
            if app.lan_peers.active {
                Watch(value: app.lan_peers.saved_revision) => draft.peer_name.set("")
                Watch(value: app.lan_peers.saved_revision) => draft.peer_url.set("")
                Section(title: tr! { "zh-Hans" => "局域网助手互联", "en" => "LAN Assistant Interop" }) {
                    Switch(id: lan_peer_enabled, label: tr! { "zh-Hans" => "允许同局域网助手操作本机", "en" => "Allow LAN Assistants to Control This Device" }, checked: app.lan_peers.server_enabled, style: switch) => app.lan_peer_set_enabled(app.lan_peers.server_enabled)
                    Switch(id: lan_peer_discoverable, label: tr! { "zh-Hans" => "自动发现", "en" => "Auto Discovery" }, checked: app.lan_peers.discoverable, style: switch) => app.lan_peer_set_discoverable(app.lan_peers.discoverable)
                    Picker(id: lan_peer_auth_mode, label: tr! { "zh-Hans" => "访问方式", "en" => "Access Mode" }, selected: app.lan_peers.auth_mode, style: menu) => app.lan_peer_set_auth_mode(app.lan_peers.auth_mode)
                    Row(gap: 12, align: center) {
                        TextInput(id: lan_peer_device_name, label: tr! { "zh-Hans" => "本机名称", "en" => "Device Name" }, value: draft.device_name, prompt: app.lan_peers.device_name)
                        Button(id: lan_peer_name_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, enabled: "" != draft.device_name, clears: draft.device_name) => app.lan_peer_set_device_name(draft.device_name)
                    }
                    Row(gap: 12, align: center) {
                        TextInput(id: lan_peer_port, label: tr! { "zh-Hans" => "监听端口", "en" => "Port" }, value: draft.port, prompt: tr! { "zh-Hans" => "{port}", "en" => "{port}"; port: app.lan_peers.port })
                        Button(id: lan_peer_port_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, enabled: "" != draft.port, clears: draft.port) => app.lan_peer_set_port(draft.port)
                    }
                    if app.lan_peers.auth_mode != LanPeerAuthMode::Open || app.lan_peers.has_token {
                        Row(gap: 8, align: center) {
                            Text(content: tr! { "zh-Hans" => "访问密钥", "en" => "Access Token" }, style: body)
                            Spacer
                            if app.lan_peers.has_token {
                                Text(content: app.lan_peers.token_preview, style: caption, emphasis: secondary, lines: 1)
                                Button(id: lan_peer_token_copy, label: tr! { "zh-Hans" => "复制", "en" => "Copy" }) => app.lan_peer_copy_token()
                                Button(id: lan_peer_token_regen, label: tr! { "zh-Hans" => "重新生成", "en" => "Regenerate" }) => app.lan_peer_regenerate_token()
                            } else {
                                Button(id: lan_peer_token_gen, label: tr! { "zh-Hans" => "生成密钥", "en" => "Generate" }) => app.lan_peer_regenerate_token()
                            }
                        }
                        Row(gap: 8, align: center) {
                            TextInput(id: lan_peer_custom_token, label: tr! { "zh-Hans" => "自定义密钥", "en" => "Custom Token" }, label_hidden: true, value: draft.custom_token, kind: secure, prompt: tr! { "zh-Hans" => "自定义密钥", "en" => "Custom token" })
                            Button(id: lan_peer_token_apply, label: tr! { "zh-Hans" => "应用", "en" => "Apply" }, enabled: "" != draft.custom_token, clears: draft.custom_token) => app.lan_peer_set_custom_token(draft.custom_token)
                            if app.lan_peers.has_token && app.lan_peers.auth_mode != LanPeerAuthMode::TokenOnly {
                                Button(id: lan_peer_token_clear, label: tr! { "zh-Hans" => "清除", "en" => "Clear" }, prominence: plain) => app.lan_peer_set_custom_token("")
                            }
                        }
                    }
                    if app.lan_peers.server_running {
                        ForEach(items: app.lan_peers.lan_urls, key: url) |item| {
                            Row(gap: 12, align: center) {
                                Text(content: item.url, style: body, lines: 1)
                                Spacer
                                Button(id: lan_peer_url_copy, label: tr! { "zh-Hans" => "复制", "en" => "Copy" }) => app.lan_peer_copy_url(item.url)
                            }
                        }
                    }
                    if "" != app.lan_peers.error {
                        Text(content: app.lan_peers.error, style: caption, emphasis: secondary, lines: 2)
                    }
                }
                Section(title: tr! { "zh-Hans" => "局域网设备", "en" => "LAN Devices" }) {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "同网段设备", "en" => "Nearby Devices" }, style: body)
                        Spacer
                        if app.lan_peers.scanning {
                            Progress(label: tr! { "zh-Hans" => "扫描中", "en" => "Scanning" })
                        }
                        Button(id: lan_peer_scan, label: tr! { "zh-Hans" => "扫描", "en" => "Scan" }, enabled: !app.lan_peers.scanning) => app.lan_peer_scan()
                    }
                    if "" != app.lan_peers.status {
                        Text(content: app.lan_peers.status, style: caption, emphasis: secondary, lines: 2)
                    }
                    ForEach(items: app.lan_peers.discovered, key: peer_id) |dev| {
                        Row(gap: 12, align: center) {
                            Column(gap: 2) {
                                Text(content: dev.name, style: body, lines: 1)
                                Text(content: dev.base_url, style: caption, emphasis: secondary, lines: 1)
                            }
                            Spacer
                            if dev.paired {
                                Text(content: tr! { "zh-Hans" => "已配对", "en" => "Paired" }, style: caption, emphasis: secondary)
                            } else if !dev.requires_token {
                                Text(content: tr! { "zh-Hans" => "可直连", "en" => "Direct" }, style: caption, emphasis: secondary)
                            } else {
                                Text(content: tr! { "zh-Hans" => "需密钥", "en" => "Token Required" }, style: caption, emphasis: secondary)
                            }
                        }
                    }
                    ForEach(items: app.lan_peers.peers, key: id) |peer| {
                        Row(gap: 10, align: center) {
                            Column(gap: 2) {
                                Text(content: peer.name, style: body, lines: 1)
                                Text(content: peer.base_url, style: caption, emphasis: secondary, lines: 1)
                                if "" != peer.status_text {
                                    Text(content: peer.status_text, style: caption, emphasis: secondary, lines: 1)
                                }
                            }
                            Spacer
                            Button(id: lan_peer_probe, label: tr! { "zh-Hans" => "测试", "en" => "Test" }) => app.lan_peer_probe(peer.id)
                            Button(id: lan_peer_remove, label: tr! { "zh-Hans" => "移除", "en" => "Remove" }, role: destructive, prominence: plain) => app.lan_peer_remove(peer.id)
                        }
                    }
                    TextInput(id: lan_peer_add_name, label: tr! { "zh-Hans" => "设备名称", "en" => "Device Name" }, value: draft.peer_name, prompt: tr! { "zh-Hans" => "客厅电脑", "en" => "Living Room PC" })
                    TextInput(id: lan_peer_add_url, label: tr! { "zh-Hans" => "地址", "en" => "Address" }, value: draft.peer_url, prompt: tr! { "zh-Hans" => "http://192.168.1.20:19840", "en" => "http://192.168.1.20:19840" })
                    Picker(id: lan_peer_add_permissions, label: tr! { "zh-Hans" => "权限", "en" => "Permissions" }, value: draft.peer_permissions, style: menu)
                    TextInput(id: lan_peer_add_token, label: tr! { "zh-Hans" => "访问密钥", "en" => "Access Token" }, value: draft.peer_token, kind: secure, prompt: tr! { "zh-Hans" => "免密直连可留空", "en" => "Leave blank for direct" })
                    Row(gap: 8, align: center) {
                        Spacer
                        Button(id: lan_peer_add_submit, label: tr! { "zh-Hans" => "添加并测试", "en" => "Add & Test" }, prominence: prominent, enabled: "" != draft.peer_name && "" != draft.peer_url, clears: draft.peer_token) => app.lan_peer_upsert(draft.peer_name, draft.peer_url, draft.peer_token, draft.peer_permissions)
                    }
                }
            }
            plugin_settings_sections(app: app, page: SettingsPage::Remote)
        }
    }
}

#[component]
pub fn settings_plugins(app: erika::Client, #[session] draft: PluginsDraft) -> impl View {
    ui! {
        Stack(align: top) {
        Watch(value: app.features.plugins) => app.visit_settings_page(SettingsPage::Plugins)
        Timer(interval: 1, enabled: app.plugins_starting) => app.plugins_tick()
        ScrollView(appear: settings_page_in) {
            Column(gap: 0) {
                Slot(id: scroll_header)
                // The phone's page keeps 16 from its sides (`phHTML`), as the
                // market's tool strip needs to fit the prototype's chips per line.
                Column(gap: 0, padding_x: if window.compact { 16.0 } else { 28.0 }) {
                    Canvas(height: if window.compact { 14.0 } else { 22.0 })
                    // `.m-tools`: the segmented control, then the category chips at
                    // the end of the line; where the line is too narrow, the chips
                    // that do not fit wrap onto the next one.
                    Flow(gap: 10) {
                        Picker(id: plugin_tab, label: tr! { "zh-Hans" => "插件", "en" => "Plugins" }, selected: app.plugin_tab, style: segmented, label_hidden: true) {
                            PickerOption(value: PluginTab::Market, label: tr! { "zh-Hans" => "市场", "en" => "Market" })
                            PickerOption(value: PluginTab::Installed, label: tr! { "zh-Hans" => "已安装 {count}", "en" => "Installed {count}"; count: app.installed_count })
                        } => app.set_plugin_tab(app.plugin_tab)
                        Spacer
                        Picker(id: plugin_category, label: tr! { "zh-Hans" => "分类", "en" => "Category" }, selected: app.plugin_category, style: chips, label_hidden: true) => app.set_plugin_category(app.plugin_category)
                        if app.plugin_tab == PluginTab::Market {
                            IconButton(id: refresh_plugins, icon: "arrow.triangle.2.circlepath", label: tr! { "zh-Hans" => "刷新", "en" => "Refresh" }, prominence: plain, enabled: !app.plugins_loading) => app.refresh_plugins()
                        }
                    }
                    if app.plugin_tab == PluginTab::Market {
                        if app.plugins_loading {
                            Canvas(height: 10)
                            Text(content: tr! { "zh-Hans" => "正在读取插件市场…", "en" => "Reading the market…" }, style: caption, emphasis: secondary)
                        } else if "" != app.plugins_error {
                            Canvas(height: 10)
                            Text(content: tr! { "zh-Hans" => "插件市场读取失败：{error}", "en" => "The market could not be read: {error}"; error: app.plugins_error }, style: caption, emphasis: secondary, lines: 2)
                        }
                    } else {
                        Canvas(height: 12)
                        Column(gap: 8) {
                            Text(content: tr! { "zh-Hans" => "可以导入 Erika 插件包（.epk）或插件文件夹。", "en" => "Import an Erika plugin package (.epk) or a plugin folder." }, style: caption, emphasis: secondary, lines: 2)
                            // A television has no files to pick from.
                            if !window.tv {
                                Row(gap: 10, align: center) {
                                    Button(id: import_plugin_script, label: tr! { "zh-Hans" => "导入文件", "en" => "Import File" }, icon: "plus", prominence: plain, pick: draft.script, files: ".epk") => app.import_plugin(draft.script)
                                    Button(id: import_plugin_folder, label: tr! { "zh-Hans" => "导入文件夹", "en" => "Import Folder" }, icon: "folder", prominence: plain, pick: draft.folder, files: "folder") => app.import_plugin(draft.folder)
                                }
                            }
                        }
                    }
                    Canvas(height: 14)
                    if app.plugin_tab == PluginTab::Installed && app.installed_count == 0 {
                        Text(content: tr! { "zh-Hans" => "还没有安装插件。去「市场」里挑一个，或者导入一个。", "en" => "No plugins yet. Pick one in the market, or import one." }, emphasis: secondary)
                    }
                    // Virtualized grid so opening the plugin marketplace builds
                    // only visible rows within the frame budget.
                    Grid(min_width: 300, gap: 12) {
                        ForEach(items: app.plugins, key: id) |plugin| {
                            plugin_card(app: app, plugin: plugin)
                        }
                    }
                    Canvas(height: 22)
                }
            }
        }
        if app.plugin_info.open {
            plugin_info(app: app)
        }
        }
    }
}

/// One plugin of the market or installed: its icon, name, author and
/// version, what it does, the permissions it declares, and what can be done
/// with it. What it says opens its page.
#[component]
pub fn plugin_card(app: erika::Client, plugin: Plugin) -> impl View {
    ui! {
        Stack(variant: settings_card) {
            Canvas {
                Shape(kind: rounded, corner: 16, stroke: control.border, stroke_width: 0.5)
            }
            Column(gap: 8, padding: 16) {
                Row(gap: 12) {
                    Button(id: plugin_card_head, label: plugin.name, variant: plugin_card_area) {
                        Row(gap: 12, align: center) {
                            plugin_icon(plugin: plugin)
                            Column(gap: 3) {
                                Text(content: plugin.name, style: headline, lines: 1)
                                Text(content: tr! { "zh-Hans" => "{author} · {version}", "en" => "{author} · {version}"; author: plugin.author, version: plugin.version }, style: caption, emphasis: secondary, lines: 1)
                            }
                        }
                    } => app.open_plugin_info(plugin.id)
                    Spacer
                    plugin_actions(app: app, plugin: plugin)
                }
                Button(id: plugin_card_body, label: plugin.name, variant: plugin_card_area) {
                    Column(gap: 8) {
                        Text(content: plugin.description, emphasis: secondary, lines: 4)
                        if "" != plugin.missing_depends {
                            Text(content: tr! { "zh-Hans" => "需要前置插件：{what}", "en" => "Requires: {what}"; what: plugin.missing_depends }, style: caption, emphasis: secondary, lines: 2)
                        } else if "" != plugin.disabled_depends {
                            Text(content: tr! { "zh-Hans" => "需要先启用：{what}", "en" => "Enable first: {what}"; what: plugin.disabled_depends }, style: caption, emphasis: secondary, lines: 2)
                        }
                        if "" != plugin.unsupported {
                            Text(content: tr! { "zh-Hans" => "Erika 暂不支持：{what}", "en" => "Erika does not support: {what}"; what: plugin.unsupported }, style: caption, emphasis: secondary, lines: 2)
                        }
                        if "" != plugin.error {
                            Text(content: tr! { "zh-Hans" => "没有载入：{error}", "en" => "Not loaded: {error}"; error: plugin.error }, style: caption, emphasis: secondary, lines: 3)
                        }
                        Flow(gap: 6) {
                            ForEach(items: plugin.tags, key: id) |tag| {
                                Stack(variant: settings_tag) {
                                    Row(padding_x: 8, padding_y: 2) {
                                        Text(content: tag.permission, style: caption, emphasis: secondary)
                                    }
                                }
                            }
                        }
                    }
                } => app.open_plugin_info(plugin.id)
                if plugin.installed {
                    Row(gap: 8, align: center) {
                        Spacer
                        Button(id: uninstall_plugin, label: tr! { "zh-Hans" => "卸载", "en" => "Uninstall" }, role: destructive, prominence: plain) => app.uninstall_plugin(plugin.id)
                    }
                }
            }
        }
    }
}

/// The plugin's `icon.png`, or the symbol its `iconId` names on a grey tile,
/// as the list icons of the design (10.9).
#[component]
pub fn plugin_icon(plugin: Plugin) -> impl View {
    ui! {
        Stack(width: 42, height: 42) {
            if let Some(image) = plugin.image {
                Image(source: image, width: 42, height: 42, fit: cover, corner: 11, label: plugin.name)
            } else {
                Canvas {
                    Shape(kind: rounded, corner: 11, fill: fill.strong)
                }
                match plugin.icon {
                    PluginIcon::Puzzle => { Label(title: plugin.name, icon: "puzzlepiece.extension", style: title3, display: icon) }
                    PluginIcon::EyeSlash => { Label(title: plugin.name, icon: "eye.slash", style: title3, display: icon) }
                    PluginIcon::Filter => { Label(title: plugin.name, icon: "line.3.horizontal.decrease", style: title3, display: icon) }
                    PluginIcon::Shield => { Label(title: plugin.name, icon: "shield", style: title3, display: icon) }
                    PluginIcon::Tv => { Label(title: plugin.name, icon: "tv", style: title3, display: icon) }
                    PluginIcon::Scissors => { Label(title: plugin.name, icon: "scissors", style: title3, display: icon) }
                    PluginIcon::External => { Label(title: plugin.name, icon: "arrow.up.right.square", style: title3, display: icon) }
                    PluginIcon::Music => { Label(title: plugin.name, icon: "music.note", style: title3, display: icon) }
                    PluginIcon::Palette => { Label(title: plugin.name, icon: "paintpalette", style: title3, display: icon) }
                    PluginIcon::Bubble => { Label(title: plugin.name, icon: "text.bubble", style: title3, display: icon) }
                    PluginIcon::Speed => { Label(title: plugin.name, icon: "speedometer", style: title3, display: icon) }
                    PluginIcon::Link => { Label(title: plugin.name, icon: "link", style: title3, display: icon) }
                    PluginIcon::Download => { Label(title: plugin.name, icon: "arrow.down.circle", style: title3, display: icon) }
                    PluginIcon::Check => { Label(title: plugin.name, icon: "checkmark", style: title3, display: icon) }
                    PluginIcon::Sparkles => { Label(title: plugin.name, icon: "sparkles", style: title3, display: icon) }
                    PluginIcon::Folder => { Label(title: plugin.name, icon: "folder", style: title3, display: icon) }
                    PluginIcon::Film => { Label(title: plugin.name, icon: "film", style: title3, display: icon) }
                    PluginIcon::Star => { Label(title: plugin.name, icon: "star", style: title3, display: icon) }
                    PluginIcon::Gear => { Label(title: plugin.name, icon: "gearshape", style: title3, display: icon) }
                    PluginIcon::Sliders => { Label(title: plugin.name, icon: "slider.horizontal.3", style: title3, display: icon) }
                    PluginIcon::Back => { Label(title: plugin.name, icon: "gobackward.10", style: title3, display: icon) }
                }
            }
        }
    }
}

/// What a plugin answered or showed with `ui.showDialog`.
#[component]
pub fn plugin_message(app: erika::Client) -> impl View {
    ui! {
        Modal(width: 460, appear: pop_in, disappear: fade) {
            Column(gap: 12, padding: 20) {
                Text(content: app.plugin_panel.message_title, style: title3, lines: 2)
                ScrollView {
                    Text(content: app.plugin_panel.message, lines: 0, selectable: true)
                }
                Row(gap: 10, align: center) {
                    Spacer
                    Button(id: plugin_message_close, label: tr! { "zh-Hans" => "好", "en" => "OK" }, prominence: prominent, shortcut: app.keys.confirm) => app.dismiss_plugin_message()
                }
            }
        }
    }
}
