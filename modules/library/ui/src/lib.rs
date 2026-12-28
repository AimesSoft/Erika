//! Media library, matching design/next-screens.js and next.css: the wall
//! of shows (番剧) and the sources (来源), where folders are added,
//! browsed, and their videos matched.
use bern::prelude::*;
use erika_library_protocol::library::{self, LibraryFilter, LibrarySort, SourceContent};
use erika_protocol::erika;
mod sources;
use sources::{
    library_sources_content, library_sources_content_props, library_sources_page,
    library_sources_page_props,
};

#[bern::value]
pub enum LibraryTab {
    #[label(tr! { "zh-Hans" => "番剧", "en" => "Shows" })]
    Shows,
    #[label(tr! { "zh-Hans" => "来源", "en" => "Sources" })]
    Sources,
}

#[bern::session]
pub struct LibraryDraft {
    pub tab: LibraryTab,
    /// The source the wall shows; 0 is all of them.
    pub source: i64,
    pub filter: LibraryFilter,
    pub sort: LibrarySort,
    /// 84 + 0.36 × (200 − 84), as in the desktop prototype.
    #[initial(125.76)]
    pub poster_size: f64,
    /// The phone's wall runs from 64 to 150: 64 + 0.36 × 86.
    #[initial(94.96)]
    pub phone_poster_size: f64,
    /// The television's wall runs from 112 to 230: 112 + 0.36 × 118
    /// (`libLayout` on the television).
    #[initial(154.48)]
    pub tv_poster_size: f64,
    pub position: String,
    /// The folder picked to add.
    pub folder: MediaSource,
    pub shared_name: String,
    pub shared_address: String,
    /// What is typed to connect to a dandanplay PC client's remote access.
    pub remote_name: String,
    pub remote_address: String,
    pub remote_token: String,
    /// What is typed to change one; empty fields keep what it has.
    pub remote_edit_name: String,
    pub remote_edit_address: String,
    pub remote_edit_token: String,
    /// What is typed while matching: a video's episode, the episode to
    /// start from by order, the episode the lowest number goes to, and the
    /// anime searched for.
    pub number: String,
    pub start: String,
    pub align: String,
    pub search: String,
    pub anime_open: bool,
}

/// Mounted everywhere: expires transient notices once their display
/// duration ends, and shows what the library says.
#[component]
pub fn library_clock(library: library::Client) -> impl View {
    ui! {
        Stack {
            Timer(interval: 1.0, enabled: library.has_notice) => library.expire_notice()
            if let Some(notice) = library.notice {
                Toast(content: notice, key: library.notice_revision, duration: 3)
            }
        }
    }
}

#[component]
pub fn library_page(
    library: library::Client,
    app: erika::Client,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        Stack {
        Watch(value: app.features.library) => library.visit()
        if (!build.modules.anime || !app.modules.anime) && library.opened != "" {
            library_preview(library: library)
        } else {
            Column(gap: 0, padding_y: if window.compact || (window.short && window.medium) { 0.0 } else { 6.0 }, appear: page_in) {
                if !(window.compact || (window.short && window.medium)) && !((app.preferences.library_sources_only || draft.tab == LibraryTab::Sources) && (library.matching.open || library.browsing)) {
                    Column(gap: 0, padding_x: if window.tv { 56.0 } else if window.medium { 24.0 } else { 32.0 }) {
                        Row(gap: 12, align: center) {
                            Text(content: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, style: large_title)
                            if !app.preferences.library_sources_only {
                                library_tabs()
                            }
                            Spacer
                            if app.preferences.library_sources_only || draft.tab == LibraryTab::Sources {
                                if !window.tv {
                                    Menu(id: mount, label: tr! { "zh-Hans" => "挂载", "en" => "Mount" }, icon: "plus", shape: capsule, height: 32) {
                                        MenuItem(id: mount_local, label: tr! { "zh-Hans" => "本地文件夹", "en" => "Local folder" }, icon: "folder", pick: draft.folder, files: "folder") => library.add_folder(draft.folder, SourceContent::Anime)
                                        MenuItem(id: mount_shared, label: tr! { "zh-Hans" => "NipaPlay共享媒体", "en" => "NipaPlay shared media" }, icon: "server.rack") => library.open_shared_mount()
                                        MenuItem(id: mount_remote, label: tr! { "zh-Hans" => "弹弹play共享媒体", "en" => "dandanplay shared media" }, icon: "server.rack") => library.open_remote_mount()
                                    }
                                }
                            } else {
                                library_zoom(app: app)
                                library_sort()
                            }
                        }
                    }
                }
                Stack(align: top_leading) {
                    // The body owns the room below the header, even when a cold
                    // catalog has just a progress row. Don't split that room
                    // between a spacer and the poster scroll view in a column.
                    Column(gap: 0) { Spacer }
                    // The page owns one subscription. Neither its width nor the
                    // selected tab is part of the query's identity.
                    Query(id: catalog, query: library.browse(if library.several_sources { draft.source } else { 0 }, draft.filter, draft.sort), presented: !app.preferences.library_sources_only && draft.tab == LibraryTab::Shows) |listing| {
                        QueryStatusHeader {
                            if window.compact || (window.short && window.medium) {
                                Column(gap: 0, padding_x: 16) {
                                    library_phone_header(app: app, library: library)
                                }
                            }
                        }
                        if window.compact || (window.short && window.medium) {
                            library_phone(app: app, library: library, listing: listing)
                        } else {
                            library_shows_content(app: app, library: library, listing: listing)
                        }
                    }
                    if app.preferences.library_sources_only || draft.tab == LibraryTab::Sources {
                        if window.compact || (window.short && window.medium) {
                            library_sources_page(app: app, library: library)
                        } else {
                            library_sources_content(app: app, library: library)
                        }
                    }
                }
            }
        }
        }
    }
}

#[component]
pub fn library_shows_content(
    app: erika::Client,
    library: library::Client,
    listing: library::LibraryListing,
) -> impl View {
    ui! {
        Column(gap: 0) {
            Column(gap: 0, padding_x: if window.tv { 56.0 } else if window.medium { 24.0 } else { 32.0 }) {
                Canvas(height: 14)
                Row(gap: 8, align: center) {
                    ForEach(items: listing.filters, key: id) |chip| {
                        library_filter(value: chip.value, count: chip.count)
                    }
                    Spacer
                    library_source_chips(library: library)
                }
            }
            library_wall(app: app, library: library, listing: listing)
        }
    }
}

/// Shows or sources (`.c-seg`).
#[component]
pub fn library_tabs(#[session] draft: LibraryDraft) -> impl View {
    ui! {
        Row(width: if window.tv { 180 } else { 124 }) {
            Picker(id: tab, label: tr! { "zh-Hans" => "番剧或来源", "en" => "Shows or sources" }, value: draft.tab, style: segmented, label_hidden: true)
        }
    }
}

/// Which source the wall shows, when there are several (`libsrc`): all of
/// them, or one, as chips after the filters.
#[component]
pub fn library_source_chips(library: library::Client, #[session] draft: LibraryDraft) -> impl View {
    ui! {
        if library.several_sources {
            Row(gap: 8, align: center) {
                if draft.source == 0 {
                    Button(id: all_sources_on, label: tr! { "zh-Hans" => "全部来源", "en" => "All sources" }, icon: "checkmark", prominence: prominent, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.source.set(0)
                } else {
                    Button(id: all_sources, label: tr! { "zh-Hans" => "全部来源", "en" => "All sources" }, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.source.set(0)
                }
                ForEach(items: library.sources, key: id) |row| {
                    if row.id == draft.source {
                        Button(id: source_on, label: row.name, icon: "checkmark", prominence: prominent, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.source.set(row.id)
                    } else {
                        Button(id: source_chip, label: row.name, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.source.set(row.id)
                    }
                }
            }
        }
    }
}

// Keep continuous zoom and scroll updates inside the wall. The catalog,
// toolbar and filters do not depend on either value.
#[component]
pub fn library_wall(
    app: erika::Client,
    library: library::Client,
    listing: library::LibraryListing,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        if window.tv {
            library_grid(app: app, library: library, listing: listing, size: draft.tv_poster_size, gap: 20.0, titles: true)
        } else {
            Pinch(id: zoom_wall, label: tr! { "zh-Hans" => "缩放海报墙", "en" => "Zoom poster wall" }, value: draft.poster_size, min: 84, max: 200) {
                library_grid(app: app, library: library, listing: listing, size: draft.poster_size, gap: if draft.poster_size < 110.0 { 10.0 } else { 20.0 }, titles: draft.poster_size >= 110.0)
            }
        }
    }
}

/// The phone's shows page (`libHTML(true)`): title and actions, tabs and
/// zoom, filters and posters share a viewport; the letter index does not.
#[component]
pub fn library_phone(
    app: erika::Client,
    library: library::Client,
    listing: library::LibraryListing,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        Pinch(id: zoom_wall_phone, label: tr! { "zh-Hans" => "缩放海报墙", "en" => "Zoom poster wall" }, value: draft.phone_poster_size, min: 64, max: 150) {
            library_grid(app: app, library: library, listing: listing, size: draft.phone_poster_size, gap: if draft.phone_poster_size < 110.0 { 10.0 } else { 12.0 }, titles: draft.phone_poster_size >= 88.0)
        }
    }
}

/// Shared by the compact shows and sources pages; navigation and actions
/// depend on the selected tab, not on a catalog response.
#[component]
pub fn library_phone_header(
    app: erika::Client,
    library: library::Client,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        Column(gap: 0) {
            Canvas(height: 7)
            Row(gap: 8, height: 48, align: center) {
                Text(content: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, style: large_title)
                Spacer
                ControlGroup(label: tr! { "zh-Hans" => "媒体库操作", "en" => "Library actions" }, height: 44) {
                    if app.preferences.library_sources_only || draft.tab == LibraryTab::Sources {
                        Menu(id: mount_phone, label: tr! { "zh-Hans" => "挂载", "en" => "Mount" }, icon: "plus", style: icon) {
                            MenuItem(id: mount_local_phone, label: tr! { "zh-Hans" => "本地文件夹", "en" => "Local folder" }, icon: "folder", pick: draft.folder, files: "folder") => library.add_folder(draft.folder, SourceContent::Anime)
                            MenuItem(id: mount_shared_phone, label: tr! { "zh-Hans" => "NipaPlay共享媒体", "en" => "NipaPlay shared media" }, icon: "server.rack") => library.open_shared_mount()
                            MenuItem(id: mount_remote_phone, label: tr! { "zh-Hans" => "弹弹play共享媒体", "en" => "dandanplay shared media" }, icon: "server.rack") => library.open_remote_mount()
                        }
                    } else {
                        library_sort_round()
                    }
                    Slot(id: phone_header_settings)
                }
            }
            if !app.preferences.library_sources_only {
                Canvas(height: 2)
                Row(gap: 10, align: center) {
                    library_tabs()
                    Spacer
                    if draft.tab == LibraryTab::Shows {
                        library_zoom(app: app)
                    }
                }
            }
        }
    }
}

/// Filters depend on the scoped wall; the navigation above them does not.
#[component]
pub fn library_phone_filters(
    library: library::Client,
    listing: library::LibraryListing,
) -> impl View {
    ui! {
        Column(gap: 0) {
            Canvas(height: 12)
            ScrollView(axis: horizontal, indicators: mouse) {
                Row(gap: 8, align: center) {
                    ForEach(items: listing.filters, key: id) |chip| {
                        library_filter(value: chip.value, count: chip.count)
                    }
                    library_source_chips(library: library)
                }
            }
            Canvas(height: 18)
        }
    }
}

/// The letter index is a sibling of the poster viewport, not part of its
/// scrolling content. Keep the keyed ForEach in the same component as its
/// position-bound ScrollView so native targets register its items.
#[component]
pub fn library_grid(
    app: erika::Client,
    library: library::Client,
    listing: library::LibraryListing,
    size: f64,
    gap: f64,
    titles: bool,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        Row(gap: 0.0, align: top) {
            ScrollView(position: draft.position, arrival: nudge) {
                Row(gap: 0.0, align: top) {
                    Canvas(width: if window.tv { 56.0 } else if window.compact { 16.0 } else if window.medium { 24.0 } else { 32.0 })
                    Column(gap: 0) {
                        if window.compact || (window.short && window.medium) {
                            library_phone_header(app: app, library: library)
                            library_phone_filters(library: library, listing: listing)
                        } else {
                            Canvas(height: 18)
                        }
                        if listing.empty {
                            Column(gap: 12, padding_y: 24) {
                                Text(content: tr! { "zh-Hans" => "还没有媒体", "en" => "No media yet" }, style: title3)
                                Button(id: add_source_empty, label: tr! { "zh-Hans" => "添加来源", "en" => "Add source" }, icon: "folder") => draft.tab.set(LibraryTab::Sources)
                            }
                        } else {
                            // `libLayout`: every row is 2 : 3 posters and 54 points for
                            // the titles, whatever the titles take.
                            Grid(min_width: size, gap: gap, row_gap: if titles { 16.0 } else { gap }, cell_ratio: 0.6666666667, cell_extra: if titles { 54.0 } else { 0.0 }, stagger: 0.016, animate: smooth) {
                                ForEach(items: listing.posters, key: id, reflow: smooth) |poster| {
                                    library_poster(library: library, poster: poster, show_details: titles)
                                }
                            }
                        }
                        Canvas(height: 48)
                    }
                    Canvas(width: if listing.empty { if window.tv { 56.0 } else if window.compact { 16.0 } else if window.medium { 24.0 } else { 32.0 } } else if window.compact { 8.0 } else { 12.0 })
                }
            }
            if !listing.empty {
                // A separate viewport keeps all letters reachable in short
                // windows without putting them in the poster scroll area.
                Column(gap: 0, width: if window.tv { 26 } else { 20 }) {
                    if !window.compact {
                        Canvas(height: 18)
                    }
                    ScrollView(indicators: hidden) {
                        Column(gap: 1) {
                            ForEach(items: listing.letters, key: letter) |letter| {
                                Button(id: index, label: letter.letter, enabled: letter.target != "", variant: library_index) {
                                    Column(gap: 0, width: if window.tv { 26 } else { 20 }, height: 18, align: center) {
                                        Text(content: letter.letter, style: caption2, font_size: 10.5, emphasis: secondary)
                                    }
                                } => draft.position.set(letter.target)
                            }
                        }
                    }
                }
                Canvas(width: if window.tv { 44.0 } else if window.compact { 8.0 } else if window.medium { 16.0 } else { 24.0 })
            }
        }
    }
}

#[component]
pub fn library_zoom(app: erika::Client, #[session] draft: LibraryDraft) -> impl View {
    ui! {
        // `.l-zoom`: 8 between the parts and 8 more on each side of the
        // slider.
        if window.tv {
            // The television's zoom: the slider between the two grids, which
            // the remote moves by a step (`.l-zs`, 132 points).
            Row(gap: 8, align: center) {
                Stack(variant: zoom_symbol) {
                    Label(title: tr! { "zh-Hans" => "缩小海报", "en" => "Smaller posters" }, icon: "square.grid.3x3", display: icon, style: caption)
                }
                Row(width: 132) {
                    Slider(id: tv_poster_size, label: tr! { "zh-Hans" => "海报大小", "en" => "Poster size" }, value: draft.tv_poster_size, min: 112, max: 230, step: 11.8, label_hidden: true)
                }
                Stack(variant: zoom_symbol) {
                    Label(title: tr! { "zh-Hans" => "放大海报", "en" => "Larger posters" }, icon: "square.grid.2x2", display: icon, style: caption)
                }
            }
        } else if window.compact {
            // The small grid in 14 points, the large in 20, as the design draws
            // them; the slider is its 28 points tall.
            Row(gap: 16, height: 28, align: center) {
                Stack(width: 14, height: 14, align: center) {
                    IconButton(id: smaller_phone, icon: "square.grid.3x3", label: tr! { "zh-Hans" => "缩小海报", "en" => "Smaller posters" }, prominence: plain, font_size: 11) => draft.phone_poster_size.set(if draft.phone_poster_size > 140.0 { 140.0 } else if draft.phone_poster_size > 130.0 { 130.0 } else if draft.phone_poster_size > 120.0 { 120.0 } else if draft.phone_poster_size > 110.0 { 110.0 } else if draft.phone_poster_size > 100.0 { 100.0 } else if draft.phone_poster_size > 90.0 { 90.0 } else if draft.phone_poster_size > 80.0 { 80.0 } else if draft.phone_poster_size > 72.0 { 72.0 } else { 64.0 })
                }
                Row(width: 120) {
                    Slider(id: phone_poster_size, label: tr! { "zh-Hans" => "海报大小", "en" => "Poster size" }, value: draft.phone_poster_size, min: 64, max: 150, label_hidden: true)
                }
                Stack(width: 20, height: 20, align: center) {
                    IconButton(id: larger_phone, icon: "square.grid.2x2", label: tr! { "zh-Hans" => "放大海报", "en" => "Larger posters" }, prominence: plain, font_size: 16) => draft.phone_poster_size.set(if draft.phone_poster_size < 72.0 { 72.0 } else if draft.phone_poster_size < 80.0 { 80.0 } else if draft.phone_poster_size < 90.0 { 90.0 } else if draft.phone_poster_size < 100.0 { 100.0 } else if draft.phone_poster_size < 110.0 { 110.0 } else if draft.phone_poster_size < 120.0 { 120.0 } else if draft.phone_poster_size < 130.0 { 130.0 } else if draft.phone_poster_size < 140.0 { 140.0 } else { 150.0 })
                }
            }
        } else {
            Row(variant: zoom_row, align: center) {
                IconButton(id: smaller, icon: "square.grid.3x3", label: tr! { "zh-Hans" => "缩小海报", "en" => "Smaller posters" }, prominence: plain, variant: zoom_smaller, shortcut: app.keys.smaller_posters) => draft.poster_size.set(if draft.poster_size > 188.0 { 188.0 } else if draft.poster_size > 176.0 { 176.0 } else if draft.poster_size > 164.0 { 164.0 } else if draft.poster_size > 152.0 { 152.0 } else if draft.poster_size > 140.0 { 140.0 } else if draft.poster_size > 128.0 { 128.0 } else if draft.poster_size > 116.0 { 116.0 } else if draft.poster_size > 104.0 { 104.0 } else if draft.poster_size > 92.0 { 92.0 } else { 84.0 })
                Row(variant: zoom_slider) {
                    Slider(id: poster_size, label: tr! { "zh-Hans" => "海报大小", "en" => "Poster size" }, value: draft.poster_size, min: 84, max: 200, label_hidden: true)
                }
                IconButton(id: larger, icon: "square.grid.2x2", label: tr! { "zh-Hans" => "放大海报", "en" => "Larger posters" }, prominence: plain, variant: zoom_larger, shortcut: app.keys.larger_posters) => draft.poster_size.set(if draft.poster_size < 96.0 { 96.0 } else if draft.poster_size < 108.0 { 108.0 } else if draft.poster_size < 120.0 { 120.0 } else if draft.poster_size < 132.0 { 132.0 } else if draft.poster_size < 144.0 { 144.0 } else if draft.poster_size < 156.0 { 156.0 } else if draft.poster_size < 168.0 { 168.0 } else if draft.poster_size < 180.0 { 180.0 } else if draft.poster_size < 192.0 { 192.0 } else { 200.0 })
            }
        }
    }
}

#[component]
pub fn library_sort(#[session] draft: LibraryDraft) -> impl View {
    ui! {
        if draft.sort == LibrarySort::Recent {
            Menu(id: sort_recent, label: draft.sort, icon: "arrow.up.arrow.down", shape: capsule, height: if window.tv { 46 } else { 32 }) {
                MenuItem(id: recent_recent, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, icon: "checkmark") => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_recent, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }) => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_recent, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }) => draft.sort.set(LibrarySort::Rating)
            }
        } else if draft.sort == LibrarySort::Name {
            Menu(id: sort_name, label: draft.sort, icon: "arrow.up.arrow.down", shape: capsule, height: if window.tv { 46 } else { 32 }) {
                MenuItem(id: recent_name, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }) => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_name, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }, icon: "checkmark") => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_name, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }) => draft.sort.set(LibrarySort::Rating)
            }
        } else if draft.sort == LibrarySort::Rating {
            Menu(id: sort_rating, label: draft.sort, icon: "arrow.up.arrow.down", shape: capsule, height: if window.tv { 46 } else { 32 }) {
                MenuItem(id: recent_rating, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }) => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_rating, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }) => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_rating, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }, icon: "checkmark") => draft.sort.set(LibrarySort::Rating)
            }
        }
    }
}

/// The phone's sort in the header's group: the same menu as an icon.
#[component]
pub fn library_sort_round(#[session] draft: LibraryDraft) -> impl View {
    ui! {
        if draft.sort == LibrarySort::Recent {
            Menu(id: sort_phone_recent, label: tr! { "zh-Hans" => "排序", "en" => "Sort" }, icon: "arrow.up.arrow.down", style: icon) {
                MenuItem(id: recent_phone_recent, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, icon: "checkmark") => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_phone_recent, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }) => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_phone_recent, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }) => draft.sort.set(LibrarySort::Rating)
            }
        } else if draft.sort == LibrarySort::Name {
            Menu(id: sort_phone_name, label: tr! { "zh-Hans" => "排序", "en" => "Sort" }, icon: "arrow.up.arrow.down", style: icon) {
                MenuItem(id: recent_phone_name, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }) => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_phone_name, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }, icon: "checkmark") => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_phone_name, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }) => draft.sort.set(LibrarySort::Rating)
            }
        } else {
            Menu(id: sort_phone_rating, label: tr! { "zh-Hans" => "排序", "en" => "Sort" }, icon: "arrow.up.arrow.down", style: icon) {
                MenuItem(id: recent_phone_rating, label: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }) => draft.sort.set(LibrarySort::Recent)
                MenuItem(id: name_phone_rating, label: tr! { "zh-Hans" => "名称（拼音）", "en" => "Name (pinyin)" }) => draft.sort.set(LibrarySort::Name)
                MenuItem(id: rating_phone_rating, label: tr! { "zh-Hans" => "评分", "en" => "Rating" }, icon: "checkmark") => draft.sort.set(LibrarySort::Rating)
            }
        }
    }
}

#[component]
pub fn library_filter(
    value: LibraryFilter,
    count: i64,
    #[session] draft: LibraryDraft,
) -> impl View {
    ui! {
        if draft.filter == value {
            Button(id: selected, label: tr! { "zh-Hans" => "{name} {count}", "en" => "{name} {count}"; name: value, count: count }, icon: "checkmark", prominence: prominent, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.filter.set(value)
        } else {
            Button(id: select, label: tr! { "zh-Hans" => "{name} {count}", "en" => "{name} {count}"; name: value, count: count }, shape: chip, height: if window.tv { 40 } else { 30 }, variant: library_chip) => draft.filter.set(value)
        }
    }
}

#[component]
pub fn library_poster(
    library: library::Client,
    poster: library::LibraryPoster,
    show_details: bool,
) -> impl View {
    ui! {
        Column(gap: 0, appear: library_card_in, disappear: library_card_out) {
            Button(id: open, label: poster.title, variant: poster) {
                Stack(align: bottom_leading) {
                    Image(source: poster.poster, aspect: 0.6666666667, fit: cover, corner: poster, label: poster.title, hero: poster, hero_key: poster.id)
                    if poster.watching {
                        Rail {
                            Canvas(from: 0, to: 1, height: 4) {
                                Shape(kind: rect, fill: text.primary, opacity: 0.18)
                            }
                            Canvas(from: 0, to: poster.progress, height: 4) {
                                Shape(kind: rect, fill: accent)
                            }
                        }
                    }
                }
                Hover(delay: 0.15) => library.prefetch(poster.id)
            } => library.open(poster.id)
            if show_details {
                Column(gap: 0) {
                    Canvas(height: 8)
                    Text(content: poster.title, style: headline, lines: 2, line_height: 19)
                    Canvas(height: 2)
                    if poster.watching {
                        Text(content: tr! { "zh-Hans" => "看到 {watched} / {episodes}", "en" => "Watched {watched} / {episodes}"; watched: poster.watched, episodes: poster.episodes }, style: caption, emphasis: secondary, line_height: 15)
                    } else if poster.watched == 0 {
                        Text(content: tr! { "zh-Hans" => "未看", "en" => "Unwatched" }, style: caption, emphasis: secondary, line_height: 15)
                    } else {
                        Text(content: tr! { "zh-Hans" => "看完", "en" => "Finished" }, style: caption, emphasis: secondary, line_height: 15)
                    }
                }
            }
        }
    }
}

/// The home page's "recently added" (`.x-sechd` over `.h-shelf` on the
/// desktop, 124-point cards 18 apart with their state; on the phone an
/// `.x-hrow` of 108-point cards 12 apart, the titles alone).
#[component]
pub fn library_recent(library: library::Client) -> impl View {
    ui! {
        if library.has_recent {
        if window.compact {
            Column(gap: 0) {
                Column(gap: 0, padding_x: 16) {
                    Canvas(height: 30)
                    Row(gap: 10, align: baseline) {
                        Text(content: tr! { "zh-Hans" => "最近添加", "en" => "Recently added" }, style: title3)
                        Spacer
                        Button(id: recent_all, label: tr! { "zh-Hans" => "全部", "en" => "All" }) {
                            Text(content: tr! { "zh-Hans" => "全部 ›", "en" => "All ›" }, font_size: 13, emphasis: secondary)
                        } => pages.library.show()
                    }
                    Canvas(height: 12)
                }
                Row(gap: 0, align: top) {
                    Canvas(width: 16)
                    ScrollView(axis: horizontal, indicators: mouse) {
                        Row(gap: 0, align: top) {
                            Row(gap: 12, align: top) {
                                ForEach(items: library.recent, key: id) |poster| {
                                    Column(gap: 0, width: 108) {
                                        library_card(library: library, poster: poster, status: false)
                                    }
                                }
                            }
                            Canvas(width: 16)
                        }
                    }
                }
            }
        } else {
            Column(gap: 0) {
                Canvas(height: 30)
                Row(gap: 10, align: baseline) {
                    Text(content: tr! { "zh-Hans" => "媒体库 · 最近添加", "en" => "Library · Recently added" }, style: title3)
                    Spacer
                    Button(id: recent_all_desktop, label: tr! { "zh-Hans" => "全部 ›", "en" => "All ›" }, prominence: plain) => pages.library.show()
                }
                Canvas(height: 12)
                ScrollView(axis: horizontal, indicators: mouse) {
                    Row(gap: 18, align: top, padding_y: 2) {
                        ForEach(items: library.recent, key: id) |poster| {
                            Column(gap: 0, width: 124) {
                                library_card(library: library, poster: poster, status: true)
                            }
                        }
                    }
                }
            }
        }
        }
    }
}

/// `pcard`: the poster, with its progress while it is being watched, the
/// title in two lines at most (14 / 19) and, when asked, its state
/// (11.5 / 15).
#[component]
pub fn library_card(
    library: library::Client,
    poster: library::LibraryPoster,
    status: bool,
) -> impl View {
    ui! {
        Column(gap: 0) {
            Button(id: open_recent, label: poster.title, variant: poster) {
                Stack(align: bottom_leading) {
                    Image(source: poster.poster, aspect: 0.6666666667, fit: cover, corner: poster, label: poster.title, hero: poster, hero_key: poster.id)
                    if poster.watching {
                        Rail {
                            Canvas(from: 0, to: 1, height: 4) {
                                Shape(kind: rect, fill: text.primary, opacity: 0.18)
                            }
                            Canvas(from: 0, to: poster.progress, height: 4) {
                                Shape(kind: rect, fill: accent)
                            }
                        }
                    }
                }
                Hover(delay: 0.15) => library.prefetch(poster.id)
            } => library.open_recent(poster.id)
            Canvas(height: 8)
            Text(content: poster.title, style: headline, lines: 2, line_height: 19)
            if status {
                Canvas(height: 2)
                if poster.watching {
                    Text(content: tr! { "zh-Hans" => "看到 {watched} / {episodes}", "en" => "Watched {watched} / {episodes}"; watched: poster.watched, episodes: poster.episodes }, style: caption, emphasis: secondary, line_height: 15)
                } else if poster.watched == 0 {
                    Text(content: tr! { "zh-Hans" => "未看", "en" => "Unwatched" }, style: caption, emphasis: secondary, line_height: 15)
                } else {
                    Text(content: tr! { "zh-Hans" => "看完", "en" => "Finished" }, style: caption, emphasis: secondary, line_height: 15)
                }
            }
        }
    }
}

/// Library remains usable when the optional anime module is disabled.
#[component]
pub fn library_preview(library: library::Client) -> impl View {
    ui! {
        ScrollView {
            Column(gap: 24, padding: 32) {
                Row(align: center) {
                    Button(id: back, label: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, icon: "chevron.left", prominence: plain) => library.close()
                    Spacer
                    if window.compact {
                        ControlGroup(label: tr! { "zh-Hans" => "媒体库操作", "en" => "Library actions" }, height: 44) {
                            Slot(id: phone_header_settings)
                        }
                    }
                }
                Row(gap: 36, align: top) {
                    Image(source: library.show.poster, width: 220, height: 330, fit: cover, corner: poster, label: library.show.title)
                    Column(gap: 14) {
                        Text(content: library.show.title, style: title)
                        Text(content: tr! { "zh-Hans" => "共 {episodes} 话 · 看到第 {watched} 话", "en" => "{episodes} episodes · {watched} watched"; episodes: library.show.episodes, watched: library.show.watched }, emphasis: secondary)
                    }
                }
            }
        }
    }
}
