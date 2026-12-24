//! Downloads (`dlHTML` in design/next-screens.js): progress is the row's
//! background, with a two-point accent edge. Adding a task reads its
//! torrent first, as NipaPlay's downloader does, and asks where it goes.
use bern::prelude::*;
use erika_downloads_protocol::downloads::{self, DownloadTab};
use erika_protocol::erika;

#[bern::session]
pub struct DownloadsDraft {
    /// The magnet link typed, the .torrent file picked, and the folder
    /// picked to download into.
    pub link: String,
    pub torrent: MediaSource,
    pub place: MediaSource,
    /// Query typed in the plugin resource search modal.
    pub search_query: String,
}

/// Mounted everywhere: the clock that reads progress while something
/// downloads, and what the downloads say.
#[component]
pub fn downloads_clock(app: erika::Client, downloads: downloads::Client) -> impl View {
    ui! {
        Stack {
            if downloads.adding.open {
                download_add(app: app, downloads: downloads)
            }
            if app.resource_search.open {
                download_resource_search(app: app)
            }
            Timer(interval: 1.0, enabled: downloads.running || downloads.has_scheduled) => downloads.tick()
            if let Some(notice) = downloads.notice {
                Toast(content: notice, key: downloads.notice_revision, duration: 3)
            }
        }
    }
}

/// Contributed into 「设置 › 下载」 via `Slot(id: settings_downloads)`.
#[component]
pub fn downloads_settings(downloads: downloads::Client) -> impl View {
    ui! {
        if downloads.available {
            Section(title: tr! { "zh-Hans" => "传输", "en" => "Transfers" }) {
                Switch(id: downloads_speed_limit_enabled, label: tr! { "zh-Hans" => "限制最大下载速度", "en" => "Limit download speed" }, checked: downloads.speed_limit_enabled, style: switch) => downloads.set_speed_limit_enabled(downloads.speed_limit_enabled)
                if downloads.speed_limit_enabled {
                    NumberInput(id: downloads_speed_limit_mbps, label: tr! { "zh-Hans" => "最大下载速度 (MB/s)", "en" => "Max download speed (MB/s)" }, current: downloads.speed_limit_mbps, min: 0.1, max: 1000, step: 0.5, precision: 1) => downloads.set_speed_limit(downloads.speed_limit_mbps)
                }
                Switch(id: downloads_settings_to_library, label: tr! { "zh-Hans" => "下载完成后加入媒体库", "en" => "Add finished downloads to the library" }, checked: downloads.to_library, style: switch) => downloads.set_to_library(downloads.to_library)
            }
        }
    }
}

#[component]
pub fn download_speed_limit_popover(downloads: downloads::Client) -> impl View {
    ui! {
        PopoverButton(id: speed_limit, label: tr! { "zh-Hans" => "限制最大下载速度", "en" => "Limit download speed" }, icon: "speedometer", placement: below) {
            Column(gap: 12, width: 280, padding: 14) {
                Row(gap: 12, align: center) {
                    Text(content: tr! { "zh-Hans" => "限制最大下载速度", "en" => "Limit download speed" })
                    Spacer
                    Switch(id: page_speed_limit_enabled, label: tr! { "zh-Hans" => "限制最大下载速度", "en" => "Limit download speed" }, label_hidden: true, style: switch, checked: downloads.speed_limit_enabled) => downloads.set_speed_limit_enabled(downloads.speed_limit_enabled)
                }
                if downloads.speed_limit_enabled {
                    NumberInput(id: page_speed_limit_mbps, label: tr! { "zh-Hans" => "最大下载速度 (MB/s)", "en" => "Max download speed (MB/s)" }, current: downloads.speed_limit_mbps, min: 0.1, max: 1000, step: 0.5, precision: 1) => downloads.set_speed_limit(downloads.speed_limit_mbps)
                }
            }
        }
    }
}

#[component]
pub fn downloads_page(downloads: downloads::Client) -> impl View {
    ui! {
        Column(gap: 0, padding_x: if window.medium { 24.0 } else { 32.0 }, padding_y: 6, appear: page_in) {
            Adaptive {
                Layout(size: expanded) {
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, style: large_title)
                        download_tabs(downloads: downloads)
                        Spacer
                        if downloads.available {
                            if downloads.speed_limit_enabled {
                                Text(content: tr! { "zh-Hans" => "限速 {limit} MB/s", "en" => "Limit {limit} MB/s"; limit: downloads.speed_limit_mbps }, style: caption, emphasis: secondary)
                            }
                            download_speed_limit_popover(downloads: downloads)
                            Button(id: add, label: tr! { "zh-Hans" => "添加任务", "en" => "Add task" }, icon: "plus", shape: capsule, height: 32, prominence: prominent) => downloads.open_add()
                        }
                    }
                }
                Layout(size: compact) {
                    Column(gap: 12) {
                        Row(gap: 12, height: 48, align: center) {
                            Text(content: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, style: large_title)
                            Spacer
                            if downloads.available {
                                download_speed_limit_popover(downloads: downloads)
                                IconButton(id: add_small, label: tr! { "zh-Hans" => "添加任务", "en" => "Add task" }, icon: "plus", prominence: plain) => downloads.open_add()
                            }
                        }
                        download_tabs(downloads: downloads)
                    }
                }
            }
            Canvas(height: 14)
            ScrollView {
                Column(gap: 14) {
                    if !downloads.available {
                        Text(content: tr! { "zh-Hans" => "这里还不能下载：浏览器和电视上没有下载器，在电脑或手机上下载。", "en" => "Downloads don't run here: the browser and the TV have no downloader. Download on a computer or phone." }, emphasis: secondary, lines: 3)
                    }
                    Stack(variant: row_group) {
                        Column(gap: 0, animate: smooth) {
                            if downloads.tab == DownloadTab::Active {
                                if downloads.active_count == 0 {
                                    Row(padding_x: 14, height: 44) {
                                        Text(content: tr! { "zh-Hans" => "没有正在下载的任务", "en" => "No downloads in progress" })
                                        Spacer
                                    }
                                }
                                ForEach(items: downloads.active, key: id, reflow: smooth) |task| {
                                    download_row(downloads: downloads, task: task)
                                }
                            } else {
                                if downloads.completed_count == 0 {
                                    Row(padding_x: 14, height: 44) {
                                        Text(content: tr! { "zh-Hans" => "还没有下载完成的文件", "en" => "No completed downloads yet" })
                                        Spacer
                                    }
                                }
                                ForEach(items: downloads.completed, key: id, reflow: smooth) |task| {
                                    download_row(downloads: downloads, task: task)
                                }
                            }
                        }
                    }
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "下载完成后加入媒体库", "en" => "Add finished downloads to the library" })
                        Spacer
                        Switch(id: to_library, label: tr! { "zh-Hans" => "下载完成后加入媒体库", "en" => "Add finished downloads to the library" }, label_hidden: true, style: switch, checked: downloads.to_library) => downloads.set_to_library(downloads.to_library)
                    }
                }
            }
            if downloads.deleting != 0 {
                Modal(width: 440, appear: pop_in, disappear: fade) {
                    Column(gap: 12, padding: 24) {
                        Text(content: tr! { "zh-Hans" => "删除任务和文件？", "en" => "Delete the download and its files?" }, style: title3)
                        Text(content: tr! { "zh-Hans" => "将从列表移除“{title}”，并删除已下载文件。此操作不可撤销。", "en" => "“{title}” leaves the list and its downloaded files are deleted. This can't be undone."; title: downloads.deleting_title }, emphasis: secondary, lines: 3)
                        Row(gap: 10, align: center) {
                            Spacer
                            Button(id: cancel_delete, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shape: capsule, height: 32) => downloads.cancel_delete()
                            Button(id: confirm_delete, label: tr! { "zh-Hans" => "删除", "en" => "Delete" }, shape: capsule, height: 32, prominence: prominent) => downloads.delete()
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn download_tabs(downloads: downloads::Client) -> impl View {
    ui! {
        Row(width: 218) {
            Picker(id: tab, label: tr! { "zh-Hans" => "下载状态", "en" => "Download status" }, selected: downloads.tab, style: segmented, label_hidden: true) {
                PickerOption(value: DownloadTab::Active, label: tr! { "zh-Hans" => "进行中 {n}", "en" => "In progress {n}"; n: downloads.active_count })
                PickerOption(value: DownloadTab::Completed, label: tr! { "zh-Hans" => "已完成 {n}", "en" => "Completed {n}"; n: downloads.completed_count })
            } => downloads.set_tab(downloads.tab)
        }
    }
}

#[component]
pub fn download_row(downloads: downloads::Client, task: downloads::DownloadTask) -> impl View {
    ui! {
        Stack(align: bottom_leading, appear: page_in, disappear: fade) {
            Rail {
                Canvas(from: 0, to: task.progress, height: 52, animate: smooth) {
                    Shape(kind: rect, fill: fill.subtle)
                }
            }
            Column(gap: 0) {
                if !task.first { Divider }
                Row(gap: 12, padding_x: 14, height: 52, align: center) {
                    Stack(width: 30, height: 30) {
                        Canvas {
                            Shape(kind: rounded, corner: 8, fill: fill.strong)
                        }
                        if task.completed {
                            Label(title: tr! { "zh-Hans" => "已完成", "en" => "Completed" }, icon: "checkmark", display: icon)
                        } else if task.failed {
                            Label(title: tr! { "zh-Hans" => "出错了", "en" => "Failed" }, icon: "xmark", display: icon)
                        } else if task.waiting_schedule {
                            Label(title: tr! { "zh-Hans" => "定时下载", "en" => "Scheduled" }, icon: "clock.arrow.circlepath", display: icon)
                        } else {
                            Label(title: tr! { "zh-Hans" => "下载", "en" => "Download" }, icon: "arrow.down", display: icon)
                        }
                    }
                    Column(gap: 1) {
                        if task.fetching {
                            if task.title == "" {
                                Text(content: tr! { "zh-Hans" => "新任务 · 正在获取元数据…", "en" => "New download · Fetching metadata…" }, font_size: 13, lines: 1)
                            } else {
                                Text(content: tr! { "zh-Hans" => "{title} · 正在获取元数据…", "en" => "{title} · Fetching metadata…"; title: task.title }, font_size: 13, lines: 1)
                            }
                        } else {
                            Text(content: task.title, font_size: 13, lines: 1)
                        }
                        if task.completed {
                            Text(content: tr! { "zh-Hans" => "{size} · 已完成", "en" => "{size} · Completed"; size: task.size }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                        } else if task.failed {
                            Text(content: tr! { "zh-Hans" => "{size} · {percent}% · 出错了：{error}", "en" => "{size} · {percent}% · Failed: {error}"; size: task.size, percent: task.percent, error: task.error }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                        } else if task.fetching {
                            Text(content: tr! { "zh-Hans" => "从网络上读取种子，可能要一会儿", "en" => "Reading the torrent from the network; this can take a while" }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                        } else if task.waiting_schedule {
                            if task.schedule_stop != "" {
                                Text(content: tr! { "zh-Hans" => "{size} · {percent}% · 定时 {start}–{stop}", "en" => "{size} · {percent}% · Scheduled {start}–{stop}"; size: task.size, percent: task.percent, start: task.schedule_start, stop: task.schedule_stop }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                            } else {
                                Text(content: tr! { "zh-Hans" => "{size} · {percent}% · 定时 {start} 开始", "en" => "{size} · {percent}% · Starts at {start}"; size: task.size, percent: task.percent, start: task.schedule_start }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                            }
                        } else if task.running {
                            if task.schedule_stop != "" {
                                Text(content: tr! { "zh-Hans" => "{size} · {percent}% · ↓ {speed} MB/s · ↑ {upload} MB/s · {stop} 暂停", "en" => "{size} · {percent}% · ↓ {speed} MB/s · ↑ {upload} MB/s · Pauses at {stop}"; size: task.size, percent: task.percent, speed: task.speed, upload: task.upload, stop: task.schedule_stop }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                            } else {
                                Text(content: tr! { "zh-Hans" => "{size} · {percent}% · ↓ {speed} MB/s · ↑ {upload} MB/s", "en" => "{size} · {percent}% · ↓ {speed} MB/s · ↑ {upload} MB/s"; size: task.size, percent: task.percent, speed: task.speed, upload: task.upload }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                            }
                        } else {
                            Text(content: tr! { "zh-Hans" => "{size} · {percent}% · 已暂停", "en" => "{size} · {percent}% · Paused"; size: task.size, percent: task.percent }, style: caption, font_size: 11.5, emphasis: secondary, lines: 1)
                        }
                    }
                    Spacer
                    // A row still being read is no task yet.
                    if task.id > 0 {
                        download_actions(downloads: downloads, task: task)
                    }
                }
            }
            Rail {
                Canvas(from: 0, to: task.progress, height: 2, animate: smooth) {
                    Shape(kind: rect, fill: accent)
                }
            }
        }
    }
}

/// A task's actions: playing (a choice of its videos when it has several,
/// streaming while it downloads), pausing or resuming, and removing.
#[component]
pub fn download_actions(downloads: downloads::Client, task: downloads::DownloadTask) -> impl View {
    ui! {
        Row(gap: 6, align: center) {
            if task.playable {
                if task.single {
                    if task.completed {
                        Button(id: play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play", shape: capsule, height: 32) => downloads.play(task.id, task.first_video)
                    } else {
                        IconButton(id: stream, label: tr! { "zh-Hans" => "边下边播", "en" => "Play while downloading" }, icon: "play", prominence: plain) => downloads.play(task.id, task.first_video)
                    }
                } else {
                    PopoverButton(id: choose_video, label: tr! { "zh-Hans" => "选择要播放的文件", "en" => "Choose a file to play" }, icon: "play") {
                        Column(gap: 2, width: 360, padding: 8) {
                            Text(content: tr! { "zh-Hans" => "选择要播放的文件", "en" => "Choose a file to play" }, style: caption, emphasis: secondary)
                            ScrollView {
                                Column(gap: 0) {
                                    ForEach(items: task.videos, key: index) |video| {
                                        Button(id: play_video, label: video.name, variant: row) {
                                            Row(gap: 8, align: center) {
                                                Text(content: video.name, lines: 1)
                                                Spacer
                                            }
                                        } => downloads.play(task.id, video.index)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !task.completed {
                if task.running {
                    IconButton(id: pause, label: tr! { "zh-Hans" => "暂停下载", "en" => "Pause download" }, icon: "pause", prominence: plain) => downloads.toggle(task.id)
                } else {
                    IconButton(id: resume, label: tr! { "zh-Hans" => "继续下载", "en" => "Resume download" }, icon: "arrow.down.circle", prominence: plain) => downloads.toggle(task.id)
                }
            }
            if task.scheduled {
                Menu(id: task_more_scheduled, label: tr! { "zh-Hans" => "更多", "en" => "More" }, icon: "ellipsis", style: icon) {
                    MenuItem(id: clear_schedule, label: tr! { "zh-Hans" => "取消定时", "en" => "Cancel schedule" }, icon: "clock.arrow.circlepath") => downloads.clear_schedule(task.id)
                    MenuItem(id: remove_task_scheduled, label: tr! { "zh-Hans" => "移除任务（保留文件）", "en" => "Remove (keep files)" }, icon: "xmark") => downloads.remove(task.id)
                    MenuItem(id: delete_task_scheduled, label: tr! { "zh-Hans" => "删除任务和文件…", "en" => "Delete with files…" }, icon: "trash") => downloads.ask_delete(task.id)
                }
            } else {
                Menu(id: task_more, label: tr! { "zh-Hans" => "更多", "en" => "More" }, icon: "ellipsis", style: icon) {
                    MenuItem(id: remove_task, label: tr! { "zh-Hans" => "移除任务（保留文件）", "en" => "Remove (keep files)" }, icon: "xmark") => downloads.remove(task.id)
                    MenuItem(id: delete_task, label: tr! { "zh-Hans" => "删除任务和文件…", "en" => "Delete with files…" }, icon: "trash") => downloads.ask_delete(task.id)
                }
            }
        }
    }
}

/// Adding a task (`dladd`, NipaPlay's 添加磁力链接): a magnet link or a
/// .torrent file, read to show what it holds, and the folder it goes to.
#[component]
pub fn download_add(
    app: erika::Client,
    downloads: downloads::Client,
    #[session] draft: DownloadsDraft,
) -> impl View {
    ui! {
        Modal(width: 600, appear: pop_in, disappear: fade) {
            ScrollView {
                Column(gap: if window.short { 8.0 } else { 12.0 }, padding: if window.short { 16.0 } else { 24.0 }) {
                    Row(gap: 8, align: center) {
                        Text(content: tr! { "zh-Hans" => "添加任务", "en" => "Add task" }, style: title2)
                        Spacer
                        IconButton(id: close_add, label: tr! { "zh-Hans" => "关闭", "en" => "Close" }, icon: "xmark", prominence: plain) => downloads.close_add()
                    }
                    TextInput(id: magnet, label: tr! { "zh-Hans" => "磁力链接", "en" => "Magnet link" }, label_hidden: true, value: draft.link, prompt: tr! { "zh-Hans" => "magnet:?xt=urn:btih:…", "en" => "magnet:?xt=urn:btih:…" }) => downloads.read_link(draft.link)
                    Row(gap: 8, align: center) {
                        Button(id: read_link, label: tr! { "zh-Hans" => "预览", "en" => "Preview" }, icon: "magnifyingglass", shape: capsule, height: 30) => downloads.read_link(draft.link)
                        if !window.tv {
                            Button(id: read_torrent, label: tr! { "zh-Hans" => "选择种子文件", "en" => "Choose a torrent file" }, icon: "folder", shape: capsule, height: 30, pick: draft.torrent, files: ".torrent") => downloads.read_file(draft.torrent)
                        }
                        if app.has_resource_search {
                            Button(id: search_resources, label: tr! { "zh-Hans" => "搜索资源", "en" => "Search resources" }, icon: "magnifyingglass", shape: capsule, height: 30) => app.open_resource_search()
                        }
                        Spacer
                    }
                    if downloads.adding.reading {
                        Text(content: tr! { "zh-Hans" => "正在读取种子…磁力链接要从网络上找，可能要一会儿。", "en" => "Reading the torrent… a magnet link is looked up on the network, which can take a while." }, style: caption, emphasis: secondary, lines: 2)
                    }
                    if let Some(problem) = downloads.adding.problem {
                        Text(content: problem, style: caption, emphasis: secondary, lines: 2)
                    }
                    if downloads.adding.read {
                        Stack(variant: row_group) {
                            Column(gap: 4, padding: 12) {
                                Text(content: downloads.adding.name, style: headline, lines: 2)
                                Text(content: tr! { "zh-Hans" => "{count} 个文件，{size}", "en" => "{count} files, {size}"; count: downloads.adding.file_count, size: downloads.adding.size }, style: caption, emphasis: secondary)
                                if downloads.adding.own_folder {
                                    Text(content: tr! { "zh-Hans" => "文件夹：{name}", "en" => "Folder: {name}"; name: downloads.adding.folder_name }, style: caption, emphasis: secondary, lines: 1)
                                }
                                Canvas(height: 4)
                                ForEach(items: downloads.adding.files, key: index) |file| {
                                    Row(gap: 8, align: center) {
                                        Text(content: file.name, style: caption, lines: 1)
                                        Spacer
                                        Text(content: file.size, style: caption, emphasis: secondary)
                                    }
                                }
                                if downloads.adding.more_files > 0 {
                                    Text(content: tr! { "zh-Hans" => "还有 {count} 个文件", "en" => "{count} more files"; count: downloads.adding.more_files }, style: caption, emphasis: tertiary)
                                }
                            }
                        }
                    }
                    Canvas(height: 4)
                    Text(content: tr! { "zh-Hans" => "保存到", "en" => "Save to" }, style: caption, emphasis: secondary)
                    Row(gap: 8, align: center) {
                        Text(content: downloads.adding.place, lines: 1)
                        Spacer
                        if !window.tv {
                            Button(id: choose_place, label: tr! { "zh-Hans" => "更改…", "en" => "Change…" }, shape: capsule, height: 28, pick: draft.place, files: "folder") => downloads.choose_place(draft.place)
                        }
                    }
                    // Quick select, a plugin's: the folders used before, and those
                    // of the library's shows the torrent's name matches.
                    if app.download_quick_select && (downloads.adding.has_places || app.has_download_suggestions) {
                        Text(content: tr! { "zh-Hans" => "快速选择", "en" => "Quick select" }, style: caption, emphasis: secondary)
                        ScrollView(axis: horizontal, indicators: mouse) {
                            Row(gap: 8, align: center) {
                                ForEach(items: app.download_suggestions, key: id) |suggestion| {
                                    Button(id: suggested_place, label: suggestion.title, icon: "film", shape: chip, height: 28, variant: library_chip) => downloads.choose_place(suggestion.folder)
                                }
                                ForEach(items: downloads.adding.places, key: id) |place| {
                                    if place.chosen {
                                        Button(id: place_chosen, label: place.name, icon: "checkmark", prominence: prominent, shape: chip, height: 28, variant: library_chip) => downloads.use_place(place.id)
                                    } else {
                                        Button(id: place, label: place.name, shape: chip, height: 28, variant: library_chip) => downloads.use_place(place.id)
                                    }
                                }
                            }
                        }
                    }
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "为任务创建独立文件夹", "en" => "A folder for each task" })
                        Spacer
                        Switch(id: own_folder, label: tr! { "zh-Hans" => "为任务创建独立文件夹", "en" => "A folder for each task" }, label_hidden: true, style: switch, checked: downloads.adding.own_folder) => downloads.set_own_folder(downloads.adding.own_folder)
                    }
                    Row(gap: 12, align: center) {
                        Text(content: tr! { "zh-Hans" => "定时下载", "en" => "Scheduled download" })
                        Spacer
                        Switch(id: add_scheduled, label: tr! { "zh-Hans" => "定时下载", "en" => "Scheduled download" }, label_hidden: true, style: switch, checked: downloads.adding.scheduled) => downloads.set_add_scheduled(downloads.adding.scheduled)
                    }
                    if downloads.adding.scheduled {
                        Row(gap: 12, align: center) {
                            Text(content: tr! { "zh-Hans" => "开始时间", "en" => "Start time" })
                            Spacer
                            TimePicker(id: add_schedule_start, label: tr! { "zh-Hans" => "开始时间", "en" => "Start time" }, label_hidden: true, current: downloads.adding.schedule_start, step: 1) => downloads.set_add_schedule_start(downloads.adding.schedule_start)
                        }
                        Row(gap: 12, align: center) {
                            Text(content: tr! { "zh-Hans" => "定时暂停", "en" => "Auto-pause" })
                            Spacer
                            Switch(id: add_schedule_stop_enabled, label: tr! { "zh-Hans" => "定时暂停", "en" => "Auto-pause" }, label_hidden: true, style: switch, checked: downloads.adding.schedule_stop_enabled) => downloads.set_add_schedule_stop_enabled(downloads.adding.schedule_stop_enabled)
                        }
                        if downloads.adding.schedule_stop_enabled {
                            Row(gap: 12, align: center) {
                                Text(content: tr! { "zh-Hans" => "暂停时间", "en" => "Pause time" })
                                Spacer
                                TimePicker(id: add_schedule_stop, label: tr! { "zh-Hans" => "暂停时间", "en" => "Pause time" }, label_hidden: true, current: downloads.adding.schedule_stop, step: 1) => downloads.set_add_schedule_stop(downloads.adding.schedule_stop)
                            }
                        }
                    }
                    Canvas(height: 8)
                    Row(gap: 10, align: center) {
                        Spacer
                        Button(id: cancel_add, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }, shape: capsule, height: 32) => downloads.close_add()
                        if downloads.adding.scheduled {
                            Button(id: confirm_add_scheduled, label: tr! { "zh-Hans" => "定时添加", "en" => "Schedule" }, icon: "clock.arrow.circlepath", shape: capsule, height: 32, prominence: prominent, clears: draft.link) => downloads.add(draft.link)
                        } else {
                            Button(id: confirm_add, label: tr! { "zh-Hans" => "添加", "en" => "Add" }, icon: "arrow.down", shape: capsule, height: 32, prominence: prominent, clears: draft.link) => downloads.add(draft.link)
                        }
                    }
                }
            }
        }
    }
}

/// Plugin-powered torrent / magnet resource search modal opened from `download_add`.
#[component]
pub fn download_resource_search(
    app: erika::Client,
    #[session] draft: DownloadsDraft,
) -> impl View {
    ui! {
        Modal(width: 680, appear: pop_in, disappear: fade) {
            Column(gap: if window.short { 8.0 } else { 12.0 }, padding: if window.short { 16.0 } else { 24.0 }) {
                Row(gap: 8, align: center) {
                    Text(content: tr! { "zh-Hans" => "搜索资源", "en" => "Search resources" }, style: title2)
                    Spacer
                    IconButton(id: close_resource_search, label: tr! { "zh-Hans" => "关闭", "en" => "Close" }, icon: "xmark", prominence: plain, shortcut: app.keys.back) => app.close_resource_search()
                }
                Row(gap: 8, align: center) {
                    TextInput(id: resource_search_query, label: tr! { "zh-Hans" => "关键词", "en" => "Keyword" }, label_hidden: true, value: draft.search_query, prompt: tr! { "zh-Hans" => "番剧名、字幕组或关键词", "en" => "Show title, fansub, or keyword" }) => app.search_resources(draft.search_query, app.resource_search.source)
                    Button(id: run_resource_search, label: tr! { "zh-Hans" => "搜索", "en" => "Search" }, icon: "magnifyingglass", shape: capsule, height: 32, prominence: prominent, enabled: !app.resource_search.searching) => app.search_resources(draft.search_query, app.resource_search.source)
                }
                ScrollView(axis: horizontal, indicators: mouse) {
                    Row(gap: 6, align: center) {
                        if "" == app.resource_search.source {
                            Button(id: resource_source_all_active, label: tr! { "zh-Hans" => "全部", "en" => "All" }, prominence: prominent, shape: chip, height: 28, variant: library_chip) => app.set_resource_search_source("")
                        } else {
                            Button(id: resource_source_all, label: tr! { "zh-Hans" => "全部", "en" => "All" }, shape: chip, height: 28, variant: library_chip) => app.set_resource_search_source("")
                        }
                        ForEach(items: app.resource_search_sources, key: id) |src| {
                            if src.id == app.resource_search.source {
                                Button(id: resource_source_selected, label: src.name, prominence: prominent, shape: chip, height: 28, variant: library_chip) => app.set_resource_search_source(src.id)
                            } else {
                                Button(id: resource_source, label: src.name, shape: chip, height: 28, variant: library_chip) => app.set_resource_search_source(src.id)
                            }
                        }
                    }
                }
                if app.resource_search.searching {
                    Progress(label: tr! { "zh-Hans" => "正在搜索…", "en" => "Searching…" })
                } else if "" != app.resource_search.error {
                    Text(content: app.resource_search.error, style: caption, emphasis: secondary, lines: 3)
                } else if !app.resource_search.has_items && "" != app.resource_search.query {
                    Text(content: tr! { "zh-Hans" => "没有找到匹配的资源", "en" => "No matching resources" }, style: caption, emphasis: secondary)
                }
                if app.resource_search.has_items {
                    if window.short {
                        Column(height: 180) {
                            download_resource_search_results(app: app)
                        }
                    } else {
                        download_resource_search_results(app: app)
                    }
                }
            }
        }
    }
}

#[component]
pub fn download_resource_search_results(app: erika::Client) -> impl View {
    ui! {
        ScrollView {
            Stack(variant: row_group) {
                Column(gap: 0) {
                    ForEach(items: app.resource_search.items, key: id) |item| {
                        Column(gap: 0) {
                            if !item.first { Divider }
                            Row(gap: 12, padding_x: 14, padding_y: 10, align: center) {
                                Column(gap: 3) {
                                    Text(content: item.title, font_size: 13, lines: 2)
                                    if "" != item.meta {
                                        Text(content: item.meta, style: caption, emphasis: secondary, lines: 1)
                                    }
                                }
                                Spacer
                                Row(gap: 6, align: center) {
                                    Button(id: preview_searched_resource, label: tr! { "zh-Hans" => "预览", "en" => "Preview" }, shape: capsule, height: 28) => app.preview_searched_resource(item.magnet)
                                    Button(id: add_searched_resource, label: tr! { "zh-Hans" => "下载", "en" => "Download" }, shape: capsule, height: 28, prominence: prominent) => app.add_searched_resource(item.magnet)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
