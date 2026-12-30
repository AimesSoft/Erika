//! The interface of Erika's shell: the window, the sidebar of the modules'
//! pages with the mini player and the account at its foot, the toolbar, and
//! the player, a layer above every page. The picture is one frame: it fills
//! the window while playing, keeps its size under the controls, and shrinks
//! into the mini player on the way back.

mod assistant;
use assistant::{assistant_popover, assistant_popover_props, assistant_chat, assistant_chat_props, assistant_overlay, assistant_overlay_props};
mod player;
use player::{danmaku_preload_dialog, danmaku_preload_dialog_props, player, player_props};
mod search;
#[cfg(any(
    feature = "bern-module-anime",
    feature = "bern-module-library",
    feature = "bern-module-downloads"
))]
use search::{search_results, search_results_props};
mod phone;
use phone::{PhoneSettings, phone_shell, phone_shell_props};

use bern::prelude::*;
#[cfg(feature = "bern-module-anime")]
use erika_anime_protocol::anime::{self, BackTo};
#[cfg(feature = "bern-module-anime")]
use erika_anime_ui::{
    details, details_props, stage_column, stage_column_props, watch_history_modal,
    watch_history_modal_props,
};
#[cfg(feature = "bern-module-downloads")]
use erika_downloads_protocol::downloads;
use erika_protocol::erika::{self, AppIcon, PlaybackSpeed, SettingsPage};
#[cfg(feature = "bern-module-account")]
mod account;
#[cfg(feature = "bern-module-account")]
use account::{account_dialogs, account_dialogs_props};
mod onboarding;
use onboarding::{onboarding, onboarding_props};
mod feature_preview;
mod help;
use help::{info_dialogs, info_dialogs_props};
mod home;
use home::{home_page, home_page_props};
mod settings;
use settings::{plugin_message, plugin_message_props, settings, settings_props};
mod plugin_info;
mod pure;
use pure::{PureDraft, link_resolving, link_resolving_props, pure_link, pure_link_props, pure_window, pure_window_props};
mod tv;
use tv::{tv_shell, tv_shell_props};

style! {
    // NipaPlay's page backgrounds, shared by both appearances and every layout.
    Stack.chat_dock { background: color(light: "#FAFAFA", dark: "#303030"), corner: 18, border: border(control.border, width: 1), shadow: shadow(6, y: 2, opacity: 0.14) }
    Stack.chat_user { background: fill.subtle, foreground: text.primary, corner: 16 }
    Button.chat_action { foreground: text.primary }
    // Reserve leading room only on macOS when the assistant page sits under
    // the unified title bar with the sidebar collapsed (clearing traffic
    // lights and the sidebar toggle); Windows and Linux keep those controls
    // in the window's own title bar above the split view.
    Stack.chat_mac_clearance { width: 0, height: 1 }
    #[target(macos)]
    Stack.chat_mac_clearance { width: 132, height: 1 }
    Stack.app_background { background: color(light: "#F2F2F2", dark: "#1E1E1E") }
    // Apple platforms keep their system presentation material and Windows
    // its acrylic, in the appearance of where they open. The browser
    // extension supplies frosted glass.
    PopoverButton { foreground: text.primary }
    #[target(linux, android)]
    PopoverButton { background: color(light: "#F2F2F2", dark: "#1E1E1E") }
    // Native split columns own their backgrounds, preserving toolbar layout.
    #[target(macos, ios, tvos)]
    Sidebar { background: color(light: "#FAFAFA", dark: "#171717") }
    #[target(macos, ios, tvos)]
    Detail { background: color(light: "#F2F2F2", dark: "#1E1E1E") }
    // A page a navigation stack pushes over the detail (e.g. Account Sync
    // settings subpages): matches the light/dark detail page background.
    #[target(macos, ios, windows, linux, android, browser)]
    Stack.detail_page { background: color(light: "#F2F2F2", dark: "#1E1E1E") }
    // Full-window dark media details page over the main shell.
    #[target(macos, ios, windows, linux, android, browser)]
    Stack.media_detail_page { background: color(light: "#1E1E1E", dark: "#1E1E1E"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF") }
    #[target(browser, windows, linux, android)]
    Stack.app_window { background: color(light: "#F2F2F2", dark: "#1E1E1E") }

    // One color each, as the design picks them: the compiler takes each
    // mode only as far as it reads there (`bern_theme::native_accent`), so
    // the pale 荧绿 and 缎带粉 darken on light surfaces by themselves and
    // stay as they are, with dark text, on dark ones.
    accents {
        crimson: "#FF2E55",
        ultramarine: "#2A51D4",
        neon: "#07FF94",
        ribbon: "#F48BA6",
    }

    // The type of the design (section 8.2 and the desktop prototype):
    // the system font at the prototype's sizes and weights.
    // `tv`: the television's sizes (next.css `.nx[data-dev="tv"]`), read
    // from across the room: `--t-lt` 34, `--t-h1` 32, `--t-h2` 22,
    // `--t-title` 17, `--t-body` 16, `--t-cap` 13.5, `--t-time` 14.
    text {
        large_title: font(size: 30, tv: 34, weight: bold),
        title: font(size: 34, weight: bold),
        title2: font(size: 28, tv: 32, weight: bold),
        title3: font(size: 19, tv: 22, weight: bold),
        headline: font(size: 14, tv: 17, weight: semibold),
        // `--t-body`: the words of the pages, 13 points on every device
        // but a television.
        body: font(size: 13, tv: 16, weight: regular),
        callout: font(size: 16, weight: semibold),
        caption: font(size: 11.5, tv: 13.5, weight: medium),
        caption2: font(size: 12.5, tv: 14, weight: semibold),
        subheadline: font(size: 8.5, weight: semibold),
        // A plugin page's code, a little smaller than the words around it.
        code: font(size: 12, tv: 15, weight: regular),
    }

    Stack.player_black { background: color(light: "#000000", dark: "#000000"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF") }
    // Pure element shadows keep bare white text, seek bars, and icons crisp
    // even over pure white frames without adding dark gradient scrims over the
    // picture. Browser/Windows/Linux use a two-layer shadow (tight contact
    // shadow + soft ambient halo); Apple platforms use a single lighter layer
    // because SwiftUI's `.shadow(radius:)` uses Gaussian sigma = r (much
    // heavier than WinUI 3's r/3) and nesting `player_ambient` over
    // `player_overlay` casts a double offscreen shadow that blackens controls.
    #[target(browser, windows, linux)]
    Stack.player_ambient { shadow: shadow(11, y: 2, opacity: 0.48) }
    #[target(browser, windows, linux)]
    Stack.player_overlay { shadow: shadow(3.5, y: 0.8, opacity: 0.90) }
    #[target(macos, ios, tvos)]
    Stack.player_overlay { shadow: shadow(2.5, y: 1, opacity: 0.35) }
    // Control groups without glass (Windows' bare glyphs, Linux's faint
    // capsule): what they show casts the same two-layer shadow over the picture.
    #[target(windows, linux)]
    Stack.player_buttons_ambient { shadow: shadow(11, y: 2, opacity: 0.48) }
    #[target(windows, linux)]
    Stack.player_buttons { shadow: shadow(3.5, y: 0.8, opacity: 0.90) }
    // The player's control groups side by side: apart where each is a
    // capsule of its own, as close as the buttons in one where they are
    // bare glyphs (Windows).
    Row.player_groups { gap: 12 }
    #[target(windows)]
    Row.player_groups { gap: 2 }
    // Desktop player top bar: on Windows it sits flush with the window's top
    // edge so its buttons share the native title-bar strip with the system
    // caption buttons; on macOS the 6 pt top inset centers the 40 pt glass
    // capsules at y = 26 pt to match the unified titlebar's traffic lights;
    // other desktops keep the 8 pt top clearance and 12 pt horizontal inset.
    Column.player_top_wrap { padding_x: 12, padding_y: 8 }
    #[target(macos)]
    Column.player_top_wrap { padding_x: 12, padding_y: 6 }
    #[target(windows)]
    Column.player_top_wrap { padding_x: 0, padding_y: 0 }
    Row.player_top_row { height: 40 }
    #[target(windows)]
    Row.player_top_row { height: fit }
    Row.player_top_left { gap: 12 }
    #[target(windows)]
    Row.player_top_left { gap: 4 }
    Column.player_title { padding_x: 4, padding_y: 0 }
    #[target(windows)]
    Column.player_title { padding_x: 4, padding_y: 4 }
    Stack.player_text { foreground: color(light: "#FFFFFF", dark: "#FFFFFF") }
    Stack.player_accent { foreground: accent }
    Stack.player_secondary { foreground: color(light: "#E6E6EB", dark: "#E6E6EB") }
    // Secondary text in a bubble (the playback settings), which follows the
    // bubble's appearance rather than lying on the picture.
    Stack.panel_secondary { foreground: text.secondary }
    Stack.matching_detail { background: fill.subtle, foreground: text.primary, corner: 14 }
    Stack.matching_poster { background: fill.strong, foreground: text.secondary, corner: 8 }
    Button.matching_card {
        background: fill.subtle,
        foreground: text.primary,
        border: border(control.border, width: 0.5),
        corner: 14, padding: 12,
        hover: background(fill.strong),
        pressed: scale(0.98, press),
    }
    Button.player_plain { foreground: color(light: "#E6E6EB", dark: "#E6E6EB"), padding: 6, pressed: scale(0.94, press), disabled: foreground(color(light: "#949499", dark: "#949499")) }
    // All four bare transport glyphs stay opaque white, including disabled
    // episode navigation; enabled still controls whether an action can run.
    IconButton.player_plain { foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), padding: 6, pressed: scale(0.94, press), disabled: foreground(color(light: "#FFFFFF", dark: "#FFFFFF")) }
    // Pure element shadows for bare player controls: keep the stronger shadow
    // on Browser/Windows/Linux, and use a lighter single-layer shadow on Apple
    // platforms to match SwiftUI/CoreAnimation's Gaussian blur radius.
    #[target(browser, windows, linux)]
    Button.player_plain { shadow: shadow(3.5, y: 0.8, opacity: 0.90) }
    #[target(browser, windows, linux)]
    IconButton.player_plain { shadow: shadow(3.5, y: 0.8, opacity: 0.90) }
    #[target(browser, windows, linux)]
    IconButton.transport { shadow: shadow(3.5, y: 0.8, opacity: 0.90) }
    #[target(macos, ios, tvos)]
    Button.player_plain { shadow: shadow(2.5, y: 1, opacity: 0.35) }
    #[target(macos, ios, tvos)]
    IconButton.player_plain { shadow: shadow(2.5, y: 1, opacity: 0.35) }
    #[target(macos, ios, tvos)]
    IconButton.transport { shadow: shadow(2.5, y: 1, opacity: 0.38) }
    Stack.player_gold { foreground: color(light: "#FFD24A", dark: "#FFD24A") }
    Stack.player_cyan { foreground: color(light: "#8EE3FF", dark: "#8EE3FF") }
    Stack.player_pink { foreground: color(light: "#FFB3C7", dark: "#FFB3C7") }
    Button.player_picture { hover: none, pressed: none }
    // mpv-style raised bottom timeline and centered speed dial.
    Stack.mpv_rate_dial { corner: 6, shadow: shadow(6, y: 2, opacity: 0.45) }
    Button.mpv_rate_reset { hover: none, pressed: opacity(0.75, press) }
    // The television's picture while the controls are hidden: it holds
    // the remote's focus without showing it.
    Button.remote_surface { hover: none, pressed: none, focus: none }
    IconButton.player_primary { font_size: 38, foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), padding: 6, hover: scale(1.08, snappy), pressed: scale(0.90, press), settle: jelly }
    #[target(browser, windows, linux)]
    IconButton.player_primary { shadow: shadow(5, y: 1, opacity: 0.85) }
    #[target(macos, ios, tvos)]
    IconButton.player_primary { shadow: shadow(3.5, y: 1, opacity: 0.40) }
    IconButton.transport { font_size: 16, foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), padding: 6, pressed: scale(0.94, press), disabled: foreground(color(light: "#FFFFFF", dark: "#FFFFFF")) }
    Stack.onboarding_art { background: color(light: "#232A52", dark: "#232A52") }
    // Cards and groups take the system's neutral fill (P2); only the
    // picture, the player and the brand art keep their own colors.
    Stack.onboarding_card { background: fill.subtle, corner: large }
    Stack.onboarding_check { foreground: on_accent }
    Stack.onboarding_swatch_label { foreground: text.secondary }
    Button.onboarding_crimson { foreground: color(light: "#FF2E55", dark: "#FF2E55"), hover: scale(1.08, snappy), pressed: scale(0.94, press) }
    Button.onboarding_blue { foreground: color(light: "#2A51D4", dark: "#2A51D4"), hover: scale(1.08, snappy), pressed: scale(0.94, press) }
    Button.onboarding_green { foreground: color(light: "#07FF94", dark: "#07FF94"), hover: scale(1.08, snappy), pressed: scale(0.94, press) }
    Button.onboarding_pink { foreground: color(light: "#F48BA6", dark: "#F48BA6"), hover: scale(1.08, snappy), pressed: scale(0.94, press) }
    Button.onboarding_card { corner: large, hover: none, pressed: scale(0.98, press), settle: jelly }
    Stack.row_group { background: fill.subtle, corner: list }
    Stack.settings_card { background: fill.subtle, corner: large }
    Stack.settings_hud { background: color(light: "#18181B", dark: "#18181B"), corner: 17 }
    Stack.settings_wordmark { foreground: color(light: "#213A6B", dark: "#FFFFFF") }
    Stack.settings_tag { background: fill.subtle, corner: 999 }
    // A plugin page's quotes and code, on a tint of their own.
    Stack.document_block { background: fill.subtle, corner: 10 }
    // The parts of a plugin's card that open its page.
    Button.plugin_card_area { hover: none, pressed: opacity(0.6, press) }
    pattern { academy: check(gap(22), band(color(light: "#000000", dark: "#000000"), 34, 0.3), gap(6), band(accent, 3, 0.92), gap(6), band(color(light: "#000000", dark: "#000000"), 34, 0.3), gap(15), band(color(light: "#FFFFFF", dark: "#FFFFFF"), 1.5, 0.5), gap(16.5), twill: true) }
    Button.theme_swatch { hover: scale(1.08, snappy), pressed: scale(0.94, press) }
    Stack.crimson_swatch { background: color(light: "#FF2E55", dark: "#FF2E55"), corner: 15 }
    Stack.ultramarine_swatch { background: color(light: "#2A51D4", dark: "#2A51D4"), corner: 15 }
    Stack.neon_swatch { background: color(light: "#07FF94", dark: "#07FF94"), corner: 15 }
    Stack.ribbon_swatch { background: color(light: "#F48BA6", dark: "#F48BA6"), corner: 15 }
    // The shapes of the design (section 6.4, next.css `--r-*`), named so
    // that each design language takes its own; these are Apple's.
    corner {
        // `--r-card`: the frame wherever it stands (the stage, the mini
        // player, the player, the empty frame) and the calendar's columns.
        card: 22,
        // The empty frame's 2-point line and its dashed line inside
        // (`.i-frame::before`, 10 in: `--r-card` less 6), each where the
        // middle of its stroke runs.
        frame_edge: 21,
        frame_dash: 15.25,
        // `--r-poster`.
        poster: 10,
        // A row's thumbnail (`.h-row .x-thumb`, `.i-rc .x-thumb`):
        // `--r-poster` less 2.
        thumb: 8,
        // `--r-l`: the film's cells (`.d-ep .x-thumb`) and the raised
        // surfaces (`.o-card`, `.o-mw`, `.m-card`, `.m-banner`).
        large: 16,
        // `--r-m`: rows of a list (`.n-row`, `.i-rc`).
        medium: 12,
        // The home page's rows (`.h-row`) and the sidebar's items
        // (`.c-navi`).
        row: 9,
        nav: 9,
        // A grouped list (`.c-list`); Fluent's rows are cards of their own
        // (`.c-li`).
        list: 14,
    }
    // Fluent 2 (`.nx[data-ds="fluent"]`): `--r-card` 8, `--r-poster` 6,
    // `--r-l` 8, `--r-m` 4, `.c-navi` 4.
    #[target(windows)]
    corner {
        card: 8,
        frame_edge: 7,
        frame_dash: 1.25,
        poster: 6,
        thumb: 4,
        large: 8,
        medium: 4,
        row: 4,
        nav: 4,
        list: 4,
    }
    // libadwaita (`.nx[data-ds="adwaita"]`): `--r-card` 12, `--r-poster` 8,
    // `--r-l` 12, `--r-m` 9, `.c-navi` 6, `.c-list` 12.
    #[target(linux)]
    corner {
        card: 12,
        frame_edge: 11,
        frame_dash: 5.25,
        poster: 8,
        thumb: 6,
        large: 12,
        medium: 9,
        row: 9,
        nav: 6,
        list: 12,
    }
    // Material 3 (`.nx[data-ds="material"]`): `--r-card` 28, `--r-poster`
    // 12, `--r-l` 16, `--r-m` 12, `.c-navi` 26, `.c-list` 20.
    #[target(android)]
    corner {
        card: 28,
        frame_edge: 27,
        frame_dash: 21.25,
        poster: 12,
        thumb: 10,
        large: 16,
        medium: 12,
        row: 12,
        nav: 26,
        list: 20,
    }
    // The web design system (`.nx[data-ds="web"]`): `--r-card` 12,
    // `--r-poster` 10, `--r-l` 12, `--r-m` 8, `.c-navi` 8, `.c-list` 12.
    #[target(browser)]
    corner {
        card: 12,
        frame_edge: 11,
        frame_dash: 5.25,
        poster: 10,
        thumb: 8,
        large: 12,
        medium: 8,
        row: 8,
        nav: 8,
        list: 12,
    }

    // The springs of the design, section 9.2.
    motion {
        press: spring(period: 0.12, damping: 1.0),
        jelly: spring(period: 0.42, damping: 0.42),
        bouncy: spring(period: 0.50, damping: 0.62),
        hero: spring(period: 0.48, damping: 0.86),
        smooth: spring(period: 0.45, damping: 1.0),
        snappy: spring(period: 0.22, damping: 0.85),
    }

    transition {
        // The playback settings panel slides in from the right (T4).
        player_feedback_in: pop(from: 0.6, jelly),
        // The controls around the frame (`.x-player .fx`, T10): in, they
        // fade and come 8 points from their edge on a spring that overshoots
        // a little; out, they leave the same way, quicker. The top bar comes
        // from above, the rest from below.
        controls_in: slide(bottom, 8, bouncy),
        controls_out: slide(bottom, 8, snappy),
        top_bar_in: slide(top, 8, bouncy),
        top_bar_out: slide(top, 8, snappy),
        // What liberika plays cannot fly with the frame (`.x-player .cv`):
        // the still grows into place over the dark ground, then the video
        // fades in over it (`video_in` with `appear_delay: 0.4`).
        video_in: fade(snappy),
        // The player around a frame that flew in (`flies_in`).
        player_in: fade(snappy),
        // Pure playback (`renderIdle`): the empty frame grows from 0.96 on a
        // jelly spring; the recent videos rise 10 points one after another.
        pure_frame_in: pop(from: 0.96, jelly),
        recent_in: slide(edge: bottom, distance: 10, jelly),
        // A new page fades in and rises 12 points (T3).
        page_in: slide(bottom, 12, smooth),
        // Full-window details (T1): dark wash fades smoothly in and out in
        // lockstep with the shared-element poster flight; filmstrip rises in.
        detail_in: fade(smooth),
        detail_out: fade(smooth),
        detail_film_in: slide(bottom, 16, bouncy),
        settings_page_in: slide(bottom, 8, smooth),
        drop_in: slide(top, 24, jelly),
        pop_in: pop(from: 0.4, bouncy),
        feature_preview_item_in: pop(from: 0.4, jelly),
        feature_preview_in: pop(from: 0.95, snappy),
        // Home timeline: draw the ruler, drop the cards, then raise "now".
        timeline_rule_in: grow(edge: leading, smooth),
        timeline_card_in: slide(edge: top, distance: 18, jelly),
        timeline_now_in: grow(edge: bottom, bouncy),
        library_card_in: slide(edge: bottom, distance: 22, smooth),
        library_card_out: pop(from: 0.86, snappy),
        calendar_column_in: slide(edge: bottom, distance: 18, jelly),
        calendar_row_in: slide(edge: bottom, distance: 10, jelly),
    }

    // Share navigation motion; each target keeps its selection palette.
    SidebarItem {
        corner: nav,
        hover: scale(1.03, snappy),
        pressed: scale(0.94, press),
        selected: system,
        settle: jelly,
    }

    // The macOS prototype uses neutral selection with accent-colored icons.
    #[target(macos)]
    SidebarItem {
        hover: background(fill.subtle) + scale(1.03, snappy),
        selected: fill(fill.strong),
    }

    // The web prototype's sidebar (`.c-navi` on the web design system):
    // pointing and selection both lay the lightest neutral fill.
    #[target(browser)]
    SidebarItem {
        corner: 8,
        hover: background(fill.subtle) + scale(1.03, snappy),
        selected: fill(fill.subtle),
    }

    // The sidebar's logo and name (`.x-brand`), lined up with the
    // navigation's icons and titles: on the web, 10 between them and the
    // header's own room at the sides.
    Row.brand { gap: 5, padding_x: 12 }
    #[target(browser)]
    Row.brand { gap: 10, padding_x: 0 }

    // A section's way to its page (`.x-more`): body text in the secondary
    // color, the primary one under the pointer.
    Button.more_link {
        foreground: text.secondary,
        hover: foreground(text.primary),
    }
    #[target(browser)]
    Button.more_link { padding: 0 }

    // Controls keep the system's look (P2); only the design's springs are
    // added (section 9.4). The one main button of a screen also has
    // `prominence: prominent`.
    Button.primary {
        size: large,
        hover: scale(1.03, snappy),
        pressed: scale(x: 0.97, y: 0.9, press),
        settle: jelly,
    }

    Button {
        hover: scale(1.03, snappy),
        pressed: scale(0.94, press),
        settle: jelly,
    }

    // What the design draws itself: the frame, posters and the film.
    // The stage of the home page and the mini player: the frame.
    Button.stage {
        corner: card,
        pressed: scale(0.98, press),
        settle: jelly,
    }
    // The web design system's cards (`--r-card`).
    #[target(browser)]
    Button.stage { corner: 12 }

    // A thumbnail clips its progress bar to the picture's corners, as the
    // stage's button does.
    Stack.thumbnail {
        corner: thumb,
    }

    // The television's settings: the panel of pages (`.s-side`, 16-point
    // corners on the raised surface) and its rows, which the focus turns
    // white.
    Stack.settings_tv_side { background: color(light: "#FAFAFA", dark: "#171717"), corner: 16 }
    Button.settings_tv_nav { corner: 23, hover: background(fill.subtle), pressed: scale(0.97, press), settle: jelly }
    // A key of the television's search keyboard (`.tv-kb .c-btn`): the
    // neutral fill, 12-point corners; the focus turns it white.
    Button.tv_key { background: fill.subtle, corner: 12, hover: none, pressed: scale(0.94, press), settle: jelly }
    // The grids beside the television's zoom slider.
    Stack.zoom_symbol { foreground: text.secondary }

    // Pure playback (design 10.2): the film in the empty frame in the
    // tertiary label color (`--on3`), a recent video's row (`.i-rc`), and
    // the key on 「继续上次」 (`.i-key kbd`).
    Stack.pure_symbol { foreground: text.placeholder }
    Button.recent_row {
        corner: medium,
        padding: 6,
        hover: background(fill.subtle),
        pressed: scale(0.98, press),
        settle: jelly,
    }
    Stack.key_chip { background: fill.strong, foreground: text.secondary, corner: 5 }
    // What 「打开链接…」 says of a link it cannot play.
    Stack.link_error { foreground: status.error }
    // The phone's recent video (`.c-li .x-thumb`): 6-point corners.
    Stack.phone_recent_thumb { corner: 6 }

    // Pages use the same NipaPlay background on phones and desktops.
    Stack.phone_page { background: color(light: "#F2F2F2", dark: "#1E1E1E") }

    // Give forms their own row fill so the page background remains visible
    // between sections instead of the platform's default grouped background.
    #[target(macos, tvos, browser)]
    Form { background: fill.subtle }
    #[target(ios)]
    Form { background: surface.raised }

    Stack.onboarding_page { background: color(light: "#F2F2F2", dark: "#1E1E1E") }

    // The symbol of a settings row (`.c-li .lic`): 28 points on the neutral
    // fill, 7-point corners.
    Stack.setting_icon { background: fill.strong, corner: 7 }
    // The phone's settings list, as the system's own: on iOS each
    // section's icon is white on a tile of the system color it is given;
    // elsewhere the icon stands bare, as Android's settings show theirs.
    #[target(ios)]
    Stack.settings_general { background: color(light: "#8E8E93", dark: "#8E8E93"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_appearance { background: color(light: "#32ADE6", dark: "#64D2FF"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_player { background: color(light: "#FF3B30", dark: "#FF453A"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_danmaku { background: color(light: "#34C759", dark: "#30D158"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_library { background: color(light: "#FF9500", dark: "#FF9F0A"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_anime { background: color(light: "#FF2D55", dark: "#FF375F"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_sync { background: color(light: "#00C7BE", dark: "#63E6E2"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_sources { background: color(light: "#5856D6", dark: "#5E5CE6"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_remote { background: color(light: "#007AFF", dark: "#0A84FF"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_downloads { background: color(light: "#30B0C7", dark: "#40C8E0"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_enhance { background: color(light: "#AF52DE", dark: "#BF5AF2"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_optional { background: color(light: "#FFCC00", dark: "#FFD60A"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_plugins { background: color(light: "#34C759", dark: "#30D158"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_keys { background: color(light: "#8E8E93", dark: "#8E8E93"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_logs { background: color(light: "#636366", dark: "#636366"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }
    #[target(ios)]
    Stack.settings_about { background: color(light: "#007AFF", dark: "#0A84FF"), foreground: color(light: "#FFFFFF", dark: "#FFFFFF"), corner: 7 }

    // A show's tags (`.d-tags span`): pills on the neutral fill.
    Stack.tag_pill { background: fill.subtle, corner: 999 }
    // Selected season inside the detail page's Liquid Glass season switcher.
    Stack.season_active_pill { background: fill.strong, corner: 999 }

    #[target(macos, ios, tvos)]
    Stack.detail_poster {
        corner: poster,
        hover: scale(1.03, snappy) + shadow(14, y: 6, opacity: 0.18),
        settle: jelly,
    }
    #[target(windows, linux, android, browser)]
    Stack.detail_poster {
        corner: poster,
    }

    Button.watch_capsule {
        hover: background(color(light: "#FFFFFF", dark: "#FFFFFF")) + foreground(color(light: "#141416", dark: "#141416")) + scale(1.02, snappy),
        pressed: background(color(light: "#E5E5EA", dark: "#E5E5EA")) + foreground(color(light: "#141416", dark: "#141416")) + scale(0.97, press),
        settle: jelly,
    }
    // An account's picture is round: the disc cuts the shoulders.
    Stack.avatar { corner: 999 }
    // No picture yet: the app's logo in white on a dark grey disc.
    Stack.avatar_blank { background: color(light: "#3A3A3C", dark: "#48484A"), corner: 999 }

    // The phone's way back (`.x-pback`): the accent, as iOS's.
    Stack.phone_back { foreground: accent }
    // The check by the app icon in use (`.x-icon-on`).
    Stack.app_icon_check { foreground: accent }

    // The phone's cards (`.ph-cards`): the thumbnail clips its progress to
    // its 12-point corners.
    // The phone's main action (`.c-btn.p.L`), across the width.
    Button.phone_main {
        pressed: scale(x: 0.97, y: 0.9, press),
        settle: jelly,
    }

    Button.phone_card {
        hover: none,
        pressed: scale(0.97, press),
        settle: jelly,
    }

    // The account's picture in place of the phone header's settings gear.
    Button.phone_avatar {
        corner: 15,
        hover: none,
        pressed: scale(0.92, press),
        settle: jelly,
    }

    Stack.phone_thumb {
        corner: 12,
    }

    Button.poster {
        corner: poster,
        hover: scale(1.03, snappy) + shadow(7, y: 5, opacity: 0.16),
        pressed: scale(0.97, press),
        settle: jelly,
    }

    Button.library_chip {
        size: large,
    }

    // The settings' pages (`.s-body`): sections 10 apart and rows of 44
    // with 14 and 6 of inset; on the web the design system's grouped list
    // (`.c-list`, rows of 52, 22 between sections).
    Form.settings_form { gap: 10, row_height: 44, padding_x: 14, padding_y: 6 }
    #[target(browser)]
    Form.settings_form { gap: 22, row_height: 52 }

    // The library's poster size (`.l-zoom`): on the web, the grid symbols
    // in the secondary color, 14 and 20, 8 from the slider's 8-point
    // margins; elsewhere the row sizes naturally to the platform's icon
    // buttons and fixed-width slider so wider native hit targets (WinUI 3
    // 36 px, GTK 34 px, Compose 48 dp) never overflow into the sort menu.
    Row.zoom_row { gap: 16 }
    Row.zoom_slider { width: 120 }
    #[target(windows, linux, android)]
    Row.zoom_row { gap: 6 }
    #[target(browser)]
    Row.zoom_row { gap: 8 }
    #[target(browser)]
    Row.zoom_slider { width: 136, padding_x: 8 }
    #[target(browser)]
    IconButton.zoom_smaller { height: 14, font_size: 14, foreground: text.secondary }
    #[target(browser)]
    IconButton.zoom_larger { height: 20, font_size: 20, foreground: text.secondary }

    Button.library_index {
        hover: scale(1.12, snappy),
        pressed: scale(0.9, press),
    }

    // A cell of the film.
    Button.film {
        corner: large,
        hover: scale(1.03, snappy) + shadow(14, y: 6, opacity: 0.18),
        pressed: scale(0.97, press),
        settle: jelly,
    }

    Button.episode_row {
        corner: row,
        padding: 6,
        hover: background(fill.subtle) + scale(1.02, snappy),
        pressed: scale(0.98, press),
        settle: jelly,
    }

    // A row of a list that is a button as a whole.
    Button.row {
        corner: row,
        padding: 6,
        hover: background(fill.subtle),
        pressed: scale(0.98, press),
        settle: jelly,
    }

    // Playback shortcuts over stills: only the white symbol is visible.
    Button.preview_play {
        corner: thumb,
        hover: none,
        pressed: scale(0.94, press),
        settle: jelly,
    }

    // The weekly calendar is a group of content cards. Only the rows
    // highlight on hover; the column itself keeps its exact geometry.
    Button.calendar_day {
        corner: card,
        background: fill.subtle,
        hover: none,
        pressed: none,
        settle: bouncy,
    }

    // Transparent full-column hit target rendered above the persistent
    // collapsed preview column so posters are not covered by `fill.subtle`.
    Button.calendar_day_hit {
        corner: card,
        hover: none,
        pressed: none,
        settle: bouncy,
    }

    Stack.calendar_selected {
        corner: card,
        border: control.border,
    }
    // The phone's open day (`.n-vrow.on`): the raised card with its hairline.
    #[target(ios)]
    Stack.calendar_selected {
        corner: card,
        background: surface.raised,
        border: border(fill.subtle, width: 0.5),
    }

    Button.calendar_row {
        corner: medium,
        hover: background(fill.subtle),
        pressed: background(fill.strong),
        settle: snappy,
    }

    IconButton {
        hover: scale(1.08, snappy),
        pressed: scale(0.84, press),
        settle: jelly,
    }
}

/// Pages of the main window. The modules add theirs; with none, the window
/// is the empty frame.
#[bern::value(pages = "main")]
pub enum MainPage {
    #[label(tr! { "zh-Hans" => "首页", "en" => "Home" })]
    Home,
    #[label(tr! { "zh-Hans" => "助手", "en" => "Assistant" })]
    Assistant,
    #[label(tr! { "zh-Hans" => "播放器", "en" => "Player" })]
    Idle,
    /// The phone's search tab; the desktop searches from the toolbar.
    #[label(tr! { "zh-Hans" => "搜索", "en" => "Search" })]
    Search,
}

/// Drafts of the main window.
#[bern::session]
pub struct ErikaDraft {
    /// The home page first; the empty frame when no module adds pages.
    #[initial(MainPage::Home)]
    pub page: MainPage,
    pub sidebar_collapsed: bool,
    /// Whether the player was expanded when the window entered full screen.
    pub fullscreen_from_player: bool,
    /// Empty while dismissed. Each window owns its presentation and draft.
    pub assistant_context: String,
    pub query: String,
    /// The video picked or dropped last.
    pub file: MediaSource,
    /// The phone's settings, pushed over the home page.
    #[initial(PhoneSettings::Closed)]
    pub phone_settings: PhoneSettings,
    /// The sections pushed over the phone's settings list.
    pub settings_path: Vec<PhoneSettings>,
}

/// The application's player: liberika plays files and links in it, and
/// each view of the video shows it (the player's frame, the mini player).
#[bern::players]
pub struct Players {
    pub video: Player,
}

/// The windows, and the menus of the Mac's menu bar: opening files,
/// folders and links, playback, the view and the settings, each with the
/// shortcut 「设置 › 快捷键」 gives it, and the about and the help, which
/// open over the main window. The files and folders chosen in the menus
/// are the main window's drafts.
#[component]
pub fn app(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[cfg(feature = "bern-module-downloads")] download_module: downloads::Client,
    windows: AppWindows,
    players: Players,
    #[session] draft: ErikaDraft,
    #[session] pure: PureDraft,
) -> impl View {
    ui! {
        WindowSet(handle: AppWindows, primary: main, accent: app.accent, appearance: app.appearance, icon: app.app_icon) {
            Window(id: main, title: tr! { "zh-Hans" => "Erika", "en" => "Erika" }, initial: open, width: 1280, height: 800, min_width: 720, min_height: 480, chrome: unified, idle_after: 3, idle_enabled: app.playing && app.expanded && !app.player.panel && !app.matching.open && !app.player.arriving && !app.player.loading.active, immersive: app.playing && app.expanded && !app.player.arriving, landscape: app.playing && app.expanded) {
                main_window(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, #[cfg(feature = "bern-module-downloads")] download_module: download_module, windows: windows, players: players)
            }
            Window(id: settings, title: tr! { "zh-Hans" => "设置", "en" => "Settings" }, width: 1000, height: 660, min_width: 1000, min_height: 660, chrome: standard) {
                settings(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
            }
            MenuBar {
                CommandMenu(role: about) {
                    CommandItem(id: menu_about, label: tr! { "zh-Hans" => "关于 Erika", "en" => "About Erika" }) => app.show_about(true)
                }
                CommandMenu(role: app) {
                    CommandItem(id: menu_settings, label: tr! { "zh-Hans" => "设置…", "en" => "Settings…" }, shortcut: app.keys.settings) => windows.settings.open()
                }
                CommandMenu(role: file) {
                    CommandItem(id: menu_open_file, label: tr! { "zh-Hans" => "打开文件…", "en" => "Open File…" }, shortcut: app.keys.open_file, pick: draft.file, files: "video") => app.open_file(draft.file)
                    CommandItem(id: menu_open_folder, label: tr! { "zh-Hans" => "打开文件夹…", "en" => "Open Folder…" }, shortcut: app.keys.open_folder, pick: pure.folder, files: "folder") => app.open_folder(pure.folder)
                    CommandItem(id: menu_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, shortcut: app.keys.open_link) => app.show_link_prompt(true)
                }
                CommandMenu(label: tr! { "zh-Hans" => "播放", "en" => "Playback" }) {
                    CommandItem(id: menu_play_pause, label: tr! { "zh-Hans" => "播放 / 暂停", "en" => "Play / Pause" }, shortcut: app.keys.play_pause, enabled: app.playing) => app.toggle_pause()
                    CommandItem(id: menu_seek_back, label: tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 Seconds" }, shortcut: app.keys.seek_back, enabled: app.playing) => app.skip(-10.0)
                    CommandItem(id: menu_seek_forward, label: tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 Seconds" }, shortcut: app.keys.seek_forward, enabled: app.playing) => app.skip(10.0)
                    Divider
                    CommandItem(id: menu_previous, label: tr! { "zh-Hans" => "上一集", "en" => "Previous Episode" }, shortcut: app.keys.previous_episode, enabled: app.playing && app.player.has_previous) => app.change_episode(-1)
                    CommandItem(id: menu_next, label: tr! { "zh-Hans" => "下一集", "en" => "Next Episode" }, shortcut: app.keys.next_episode, enabled: app.playing && app.player.has_next) => app.change_episode(1)
                    Divider
                    CommandMenu(label: tr! { "zh-Hans" => "倍速", "en" => "Speed" }) {
                        CommandItem(id: menu_speed_down, label: tr! { "zh-Hans" => "减速", "en" => "Slower" }, shortcut: app.keys.speed_down, enabled: app.playing) => app.step_speed(-1)
                        CommandItem(id: menu_speed_up, label: tr! { "zh-Hans" => "加速", "en" => "Faster" }, shortcut: app.keys.speed_up, enabled: app.playing) => app.step_speed(1)
                        CommandItem(id: menu_speed_reset, label: tr! { "zh-Hans" => "恢复原速", "en" => "Reset Speed" }, shortcut: app.keys.speed_reset, enabled: app.playing) => app.reset_speed()
                        Divider
                        CommandItem(id: menu_speed_half, label: tr! { "zh-Hans" => "0.5×", "en" => "0.5×" }, checked: app.preferences.speed == PlaybackSpeed::Half) => app.set_speed(PlaybackSpeed::Half)
                        CommandItem(id: menu_speed_slow, label: tr! { "zh-Hans" => "0.75×", "en" => "0.75×" }, checked: app.preferences.speed == PlaybackSpeed::Slow) => app.set_speed(PlaybackSpeed::Slow)
                        CommandItem(id: menu_speed_normal, label: tr! { "zh-Hans" => "1.0×", "en" => "1.0×" }, checked: app.preferences.speed == PlaybackSpeed::Normal) => app.set_speed(PlaybackSpeed::Normal)
                        CommandItem(id: menu_speed_fast, label: tr! { "zh-Hans" => "1.25×", "en" => "1.25×" }, checked: app.preferences.speed == PlaybackSpeed::Fast) => app.set_speed(PlaybackSpeed::Fast)
                        CommandItem(id: menu_speed_faster, label: tr! { "zh-Hans" => "1.5×", "en" => "1.5×" }, checked: app.preferences.speed == PlaybackSpeed::Faster) => app.set_speed(PlaybackSpeed::Faster)
                        CommandItem(id: menu_speed_double, label: tr! { "zh-Hans" => "2.0×", "en" => "2.0×" }, checked: app.preferences.speed == PlaybackSpeed::Double) => app.set_speed(PlaybackSpeed::Double)
                    }
                    Divider
                    CommandItem(id: menu_mute, label: tr! { "zh-Hans" => "静音", "en" => "Mute" }, shortcut: app.keys.mute, checked: app.player.muted, enabled: app.playing) => app.toggle_mute()
                    CommandItem(id: menu_screenshot, label: tr! { "zh-Hans" => "截图", "en" => "Screenshot" }, shortcut: app.keys.screenshot, enabled: app.playing) => app.screenshot()
                }
                CommandMenu(role: view) {
                    CommandItem(id: menu_fullscreen, label: tr! { "zh-Hans" => "全屏播放", "en" => "Full Screen Playback" }, shortcut: app.keys.fullscreen) => windows.main.toggle_fullscreen()
                    if build.modules.danmaku {
                        CommandItem(id: menu_danmaku, label: tr! { "zh-Hans" => "显示弹幕", "en" => "Show Danmaku" }, shortcut: app.keys.toggle_danmaku, checked: app.preferences.show_danmaku, enabled: app.features.danmaku) => app.set_preference("show_danmaku", !app.preferences.show_danmaku)
                    }
                    CommandItem(id: menu_debug_hud, label: tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" }, shortcut: app.keys.toggle_debug_hud, checked: app.player.debug_hud, enabled: app.playing) => app.toggle_debug_hud()
                }
                CommandMenu(role: help) {
                    CommandItem(id: menu_help, label: tr! { "zh-Hans" => "Erika 帮助", "en" => "Erika Help" }, shortcut: "cmd+?") => app.show_help(true)
                }
            }
        }
    }
}

/// The sidebar and the page, with the player above both while it plays.
#[component]
pub fn main_window(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[cfg(feature = "bern-module-downloads")] download_module: downloads::Client,
    windows: AppWindows,
    players: Players,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Stack(variant: app_window, reduce_motion: app.preferences.reduce_motion) {
            Watch(value: draft.page) => draft.assistant_context.set("")
            Watch(value: app.chat.enabled) => draft.assistant_context.set("")
            // Track this only while windowed, so leaving the player preserves
            // full screen chosen before playback.
            if !window.fullscreen {
                Watch(value: app.expanded) => draft.fullscreen_from_player.set(app.expanded)
            } else if draft.fullscreen_from_player && !app.expanded {
                Watch(value: app.expanded) => windows.main.toggle_fullscreen()
            }
            Timer(interval: 0.25, enabled: app.playing || app.player.loading.active) => app.player_tick()
            // Expire transient toasts once their display duration ends so
            // newly mounted windows/overlays never replay stale notices.
            Timer(interval: 1.0, enabled: app.has_notice) => app.expire_notice()
            // Open the settings window whenever global search targets a page.
            if app.settings_open_revision > 0 {
                Watch(value: app.settings_open_revision) => windows.settings.open()
            }
            // The frame that flew in has landed by now, under the player.
            Timer(interval: 0.6, enabled: app.player.arriving) => app.arrive()
            if build.modules.account && app.features.account {
                Timer(interval: 60, enabled: app.bangumi.signed_in) => app.check_bangumi_session()
            }
            Slot(id: background)
            if app.onboarding.visible {
                Stack(enabled: false) {
                    main_shell(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, #[cfg(feature = "bern-module-downloads")] download_module: download_module, windows: windows, players: players)
                }
                onboarding(app: app)
            } else {
                Stack(hero: onboarding_window) {
                    main_shell(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, #[cfg(feature = "bern-module-downloads")] download_module: download_module, windows: windows, players: players)
                }
            }
            if build.modules.account && app.features.account {
                account_dialogs(app: app, settings_window: false)
            }
            if build.modules.anime && app.modules.anime && anime.watch_history_open {
                watch_history_modal(app: app, anime: anime)
            }
            if app.chat.enabled && !app.onboarding.visible && draft.assistant_context != "" {
                assistant_overlay(app: app)
            }
            info_dialogs(app: app)
            danmaku_preload_dialog(app: app)
            if let Some(asking) = app.peer_asking {
                Modal(width: 420, appear: pop_in, disappear: fade) {
                    Column(gap: 14, padding: 24) {
                        Column(gap: 4) {
                            Text(content: tr! { "zh-Hans" => "局域网助手请求", "en" => "LAN Assistant Request" }, style: title3)
                            Text(content: asking.remote_addr, style: caption, emphasis: secondary, lines: 1)
                        }
                        Stack(variant: document_block, align: leading) {
                            Row(padding: 12) {
                                Text(content: asking.summary, lines: 5)
                                Spacer
                            }
                        }
                        Row(gap: 10, align: center) {
                            Spacer
                            Button(id: peer_inbound_deny, label: tr! { "zh-Hans" => "拒绝", "en" => "Deny" }, shape: capsule, height: 32) => app.peer_decide_inbound(false)
                            Button(id: peer_inbound_allow, label: tr! { "zh-Hans" => "允许", "en" => "Allow" }, shape: capsule, height: 32, prominence: prominent) => app.peer_decide_inbound(true)
                        }
                    }
                }
            }
            if app.plugin_panel.has_message {
                plugin_message(app: app)
            }
            if !(app.playing && app.expanded) {
                if let Some(notice) = app.notice {
                    Toast(content: notice, key: app.notice_revision, duration: 3)
                }
            }
        }
    }
}

#[component]
pub fn main_shell(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[cfg(feature = "bern-module-downloads")] download_module: downloads::Client,
    windows: AppWindows,
    players: Players,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Stack {
            Stack(enabled: !app.playing || !app.expanded) {
            // A foldable open flat (design 3.1) or a phone in landscape
            // (short + compact/medium viewport): keep the phone's tab shell
            // (portrait bottom bar / landscape leading rail).
            if window.unfolded || (window.short && (window.compact || window.medium)) {
                phone_shell(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
            } else {
            Adaptive(id: shell) {
            // A phone (design 3.1): the pages are tabs, search the last.
            Layout(size: compact) {
                phone_shell(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
            }
            // A television (design 3.1, 6.2): the tabs along the top,
            // search the first, driven by the remote's focus.
            Layout(size: tv) {
                tv_shell(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
            }
            Layout(size: expanded) {
            // Pure playback (design 10.2): no module adds pages, so no
            // sidebar; the window is the empty frame.
            if !(build.modules.anime && app.features.anime) && !(build.modules.library && app.features.library) && !(build.modules.downloads && app.features.downloads) && !app.chat.enabled {
                pure_window(app: app, windows: windows)
            } else {
            // A show's details cover the whole window, sidebar included, as
            // a page of their own. What they cover stays mounted, so closing
            // them returns to the same page, selection and scroll position;
            // the opaque detail surface covers the viewport and intercepts
            // pointer input without toggling `enabled` across the whole tree.
            Stack {
            SplitView {
                Sidebar(id: pages, selection: draft.page, collapsed: draft.sidebar_collapsed) {
                    // The logo and name; Windows and Linux show them in the
                    // title bar instead.
                    SidebarHeader(role: title) {
                        // Material's rail has 「打开」 at its top (design 6.2).
                        if window.rail {
                            if window.short {
                                IconButton(id: open_rail_short, label: tr! { "zh-Hans" => "打开", "en" => "Open" }, icon: "plus", font_size: 18, height: 36, prominence: prominent, pick: draft.file, files: "video") => app.open_file(draft.file)
                            } else {
                                IconButton(id: open_rail, label: tr! { "zh-Hans" => "打开", "en" => "Open" }, icon: "plus", font_size: 22, height: 56, prominence: prominent, pick: draft.file, files: "video") => app.open_file(draft.file)
                            }
                        } else {
                        // Match the navigation icon centers and title column.
                        Row(variant: brand, align: center) {
                            // `.x-brand img`: follows the chosen app icon.
                            if app.app_icon == AppIcon::Skin {
                                Image(source: "design/brand/erika-icon-export/skin/logo/erika-logo-icon-128.png", width: 22, height: 22, label: tr! { "zh-Hans" => "Erika", "en" => "Erika" })
                            } else {
                                Image(source: "design/assets/icon.png", width: 22, height: 22, label: tr! { "zh-Hans" => "Erika", "en" => "Erika" })
                            }
                            Text(content: tr! { "zh-Hans" => "Erika", "en" => "Erika" }, style: headline)
                        }
                        }
                    }
                    SidebarItem(value: MainPage::Home, label: tr! { "zh-Hans" => "首页", "en" => "Home" }, icon: "house")
                    if build.modules.anime && app.features.anime {
                        SidebarItem(value: MainPage::New, label: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, icon: "calendar")
                    }
                    if build.modules.library && app.features.library {
                        SidebarItem(value: MainPage::Library, label: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, icon: "film.stack")
                    }
                    if build.modules.downloads && app.features.downloads {
                        SidebarItem(value: MainPage::Downloads, label: tr! { "zh-Hans" => "下载", "en" => "Downloads" }, icon: "arrow.down.circle", badge: download_module.active_count)
                    }
                    if app.chat.enabled {
                        SidebarItem(value: MainPage::Assistant, label: tr! { "zh-Hans" => "助手", "en" => "Assistant" }, icon: "erika-ui/assets/assistant.svg")
                    }
                    SidebarFooter {
                        // The mini player keeps its place while its picture
                        // flies into the frame, so the sidebar does not move.
                        if app.playing && (!app.expanded || app.player.arriving) {
                            mini_player(app: app, players: players)
                        }
                        if window.rail {
                            if window.short {
                                if build.modules.account && app.features.account {
                                    Button(id: accounts_rail_short, label: tr! { "zh-Hans" => "账号与设置", "en" => "Account and Settings" }, variant: row) {
                                        avatar(app: app)
                                    } => app.open_settings_page(SettingsPage::Account)
                                } else {
                                    IconButton(id: settings_rail_short, icon: "gearshape", label: tr! { "zh-Hans" => "设置", "en" => "Settings" }, prominence: plain) => windows.settings.open()
                                }
                            } else {
                                Column(gap: 10, align: center) {
                                    if build.modules.account && app.features.account {
                                        Button(id: accounts_rail, label: tr! { "zh-Hans" => "账号", "en" => "Accounts" }, variant: row) {
                                            avatar(app: app)
                                        } => app.show_account_picker(true)
                                    }
                                    IconButton(id: settings_rail, icon: "gearshape", label: tr! { "zh-Hans" => "设置", "en" => "Settings" }, prominence: plain) => windows.settings.open()
                                }
                            }
                        } else {
                        Row(gap: 10, align: center) {
                            // The account opens the accounts, to choose
                            // which one to sign in to.
                            if build.modules.account && app.features.account {
                                Button(id: accounts, label: tr! { "zh-Hans" => "账号", "en" => "Accounts" }, variant: row, width: fill) {
                                    Row(gap: 10, align: center) {
                                        avatar(app: app)
                                        Column(gap: 1) {
                                            Text(content: app.user_name, style: headline, lines: 1)
                                            Text(content: app.user_account, style: caption, emphasis: secondary)
                                        }
                                        Spacer
                                    }
                                } => app.show_account_picker(true)
                            } else {
                                Spacer
                            }
                            IconButton(id: settings, icon: "gearshape", label: tr! { "zh-Hans" => "设置", "en" => "Settings" }, prominence: plain, shortcut: app.keys.settings) => windows.settings.open()
                        }
                        }
                    }
                }
                Detail(titled: false) {
                    Stack {
                        if !(draft.page == MainPage::Assistant && app.chat.enabled) {
                            Stack {
                                Column(gap: 0) { Spacer }
                                desktop_toolbar(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows)
                            }
                        }
                        match draft.page {
                            MainPage::Home => {
                                home_page(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
                            }
                            MainPage::Assistant => {
                                if app.chat.enabled && draft.assistant_context == "" {
                                    assistant_chat(app: app, context: draft.assistant_context, library: false, page: true)
                                }
                            }
                            _ => {
                                PageContent(slot: main, selected: draft.page)
                            }
                        }
                    }
                }
            }
            if build.modules.anime && app.modules.anime && anime.opened != "" && (anime.back == BackTo::Search || (draft.page == MainPage::Home && !anime.opened_from_schedule && anime.back == BackTo::Home) || (draft.page == MainPage::New && anime.opened_from_schedule) || (build.modules.library && draft.page == MainPage::Library && anime.back == BackTo::Library)) {
                Stack(variant: media_detail_page, appearance: dark, tint: text.primary, align: top_leading, appear: detail_in, disappear: detail_out) {
                    if build.modules.anime && anime.detail_wash_ready {
                        detail_toolbar(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
                    }
                    details(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
                    if !window.menu_bar && !window.fullscreen {
                        Row(gap: 0, align: top) {
                            Spacer
                            Stack(variant: player_buttons_ambient) {
                                Stack(variant: player_buttons) {
                                    WindowButtons(edge: trailing)
                                }
                            }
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
            }
            }
            }
            if app.playing && app.expanded {
                // In pure playback the frame is where the player's frame
                // steps back to: the picture fades in over it, then the
                // controls (`plOpen` with `fromIdle`), and fades out on the
                // way back.
                if !(build.modules.anime && app.features.anime) && !(build.modules.library && app.features.library) && !(build.modules.downloads && app.features.downloads) && !app.chat.enabled {
                    Stack(appear: fade, disappear: fade) {
                        player(app: app, players: players, windows: windows)
                    }
                } else if app.player.flies_in {
                    // The picture flies from the mini player or the stage
                    // over the page it leaves; the player comes in around
                    // it as it lands.
                    Stack(appear: player_in, appear_delay: 0.3) {
                        player(app: app, players: players, windows: windows)
                    }
                } else {
                    player(app: app, players: players, windows: windows)
                }
            }
        }
    }
}

/// Desktop actions beside the sidebar; hidden while full-window details cover the shell.
#[component]
pub fn desktop_toolbar(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    windows: AppWindows,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        Toolbar {
            Spacer
            if app.chat.enabled && draft.page != MainPage::Assistant {
                if build.modules.library && draft.page == MainPage::Library {
                    PopoverButton(id: library_assistant, icon: "erika-ui/assets/assistant.svg", font_size: 20, label: tr! { "zh-Hans" => "询问媒体库助手", "en" => "Ask about the library" }, placement: below, panel_appearance: window) {
                        assistant_popover(app: app, context: draft.assistant_context, library: true)
                    }
                } else {
                    PopoverButton(id: open_assistant, icon: "erika-ui/assets/assistant.svg", font_size: 20, label: tr! { "zh-Hans" => "询问 Erika", "en" => "Ask Erika" }, placement: below, panel_appearance: window) {
                        assistant_popover(app: app, context: draft.query, library: false)
                    }
                }
            }
            Search(id: search, value: draft.query, style: palette, display: icon, width: 640, height: 480, panel_prompt: tr! { "zh-Hans" => "搜索番剧、剧集、设置和操作", "en" => "Search shows, episodes, settings and actions" }, prompt: tr! { "zh-Hans" => "搜索", "en" => "Search" }, shortcut: app.keys.search) {
                search_results(app: app, #[cfg(feature = "bern-module-anime")] anime: anime, windows: windows, phone: false)
            }
            if !window.rail {
                IconButton(id: open_file, label: tr! { "zh-Hans" => "打开", "en" => "Open" }, icon: "folder", pick: draft.file, files: "video", shortcut: app.keys.open_file) => app.open_file(draft.file)
            }
        }
    }
}

/// Full-window media details only keep the leading back button.
#[component]
pub fn detail_toolbar(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
) -> impl View {
    ui! {
        Toolbar {
            if build.modules.anime {
                if window.menu_bar {
                    ControlGroup(height: 36) {
                        IconButton(id: back, icon: "chevron.left", font_size: 16, label: anime.back, shortcut: app.keys.back) => anime.close()
                    }
                } else {
                    IconButton(id: back_plain, icon: "chevron.left", label: anime.back, shortcut: app.keys.back) => anime.close()
                }
            }
            Spacer
            if app.chat.enabled && build.modules.anime && anime.detail_actions_ready {
                PopoverButton(id: details_assistant, label: tr! { "zh-Hans" => "询问这部作品", "en" => "Ask about this title" }, icon: "erika-ui/assets/assistant.svg", font_size: 20, placement: below) {
                    assistant_popover(app: app, context: anime.show.title, library: false)
                }
            }
        }
    }
}

/// The account's picture; the white outline of the app's logo on a dark
/// grey disc until the account has one of its own.
#[component]
pub fn avatar(app: erika::Client) -> impl View {
    ui! {
        Stack(variant: avatar_blank, width: 30, height: 30, align: center) {
            Svg(source: "design/brand/erika-icon-export/svg/erika-mono-white.svg", width: 23, height: 23, label: tr! { "zh-Hans" => "头像", "en" => "Avatar" })
            if let Some(picture) = app.user_avatar {
                Image(source: picture, width: 30, height: 30, corner: 15, fit: cover, label: app.user_name)
            }
        }
    }
}

/// A foldable's right half (design 3.1): what the left half opened, and until
/// then the frame of what was watched last.
#[component]
pub fn fold_side(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
) -> impl View {
    ui! {
        Stack(variant: phone_page, align: top_leading) {
            if build.modules.anime && app.modules.anime && anime.opened != "" {
                Stack(appearance: dark, tint: text.primary, appear: detail_in, disappear: detail_out) {
                    details(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
                }
            } else if build.modules.anime && app.modules.anime {
                stage_column(anime: anime)
            }
        }
    }
}

/// Leaf progress strip for mini players so 250 ms progress ticks stay isolated
/// from image/video hosts and transport buttons.
#[component]
pub fn mini_player_progress(app: erika::Client, width: f64) -> impl View {
    ui! {
        Stack(width: width, height: 3) {
            Rail {
                Canvas(from: 0, to: app.progress, height: 3) {
                    Shape(kind: rect, fill: accent)
                }
            }
        }
    }
}

/// Leaf elapsed caption for the desktop sidebar mini player.
#[component]
pub fn mini_player_elapsed(app: erika::Client) -> impl View {
    ui! {
        Text(content: tr! { "zh-Hans" => "{subtitle} · {elapsed, duration, mm:ss}", "en" => "{subtitle} · {elapsed, duration, mm:ss}"; subtitle: app.subtitle, elapsed: app.elapsed }, style: caption, emphasis: secondary)
    }
}

/// The frame shrunk into the foot of the sidebar: its bottom edge is the
/// progress. Clicking it grows the frame back.
#[component]
pub fn mini_player(app: erika::Client, players: Players) -> impl View {
    ui! {
        Column(gap: 8, appear: fade, disappear: fade) {
            Button(id: mini, label: app.title, variant: stage) {
                Stack(align: bottom_leading) {
                    Image(source: app.still, width: 208, height: 117, corner: card, fit: cover, label: app.title, hero: frame, hero_key: app.title)
                    // What liberika plays shows here while the frame is
                    // shrunk.
                    if app.video && !app.expanded {
                        Stack(width: 208, height: 117) {
                            Video(id: mini_video, player: players.video, label: app.title, controls: none, corner: card, appear: video_in, appear_delay: 0.4)
                        }
                    }
                    mini_player_progress(app: app, width: 208.0)
                }
            } => app.expand()
            Row(gap: 4, align: center) {
                Column(gap: 2) {
                    Text(content: app.title, style: footnote)
                    mini_player_elapsed(app: app)
                }
                Spacer
                if app.paused {
                    IconButton(id: mini_play, icon: "play.fill", label: tr! { "zh-Hans" => "播放", "en" => "Play" }) => app.toggle_pause()
                } else {
                    IconButton(id: mini_pause, icon: "pause.fill", label: tr! { "zh-Hans" => "暂停", "en" => "Pause" }) => app.toggle_pause()
                }
                IconButton(id: mini_close, icon: "xmark", label: tr! { "zh-Hans" => "关闭", "en" => "Close" }) => app.close_player()
            }
        }
    }
}
