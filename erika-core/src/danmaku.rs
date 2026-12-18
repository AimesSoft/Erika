//! Danmaku: liberika draws the comments of the files the user mounts, and
//! the user's own, over the video; the settings say how.
use super::*;
use crate::kernel::DanmakuConfig;
use std::io::Read;

/// The largest danmaku file read, in bytes.
const LARGEST: u64 = 64 << 20;
/// How far the danmaku offset goes either way, in seconds.
const OFFSET_LIMIT: f64 = 600.0;
/// The composer's colors before plugins add any: white, black, yellow,
/// green, red and blue of the common sending palette, each with its dot.
const SEND_COLORS: [(i64, &str); 6] = [
    (0xFFFFFF, "⚪"),
    (0x000000, "⚫"),
    (0xFFFF00, "🟡"),
    (0x04CD00, "🟢"),
    (0xFE0502, "🔴"),
    (0x4266BE, "🔵"),
];
const WHITE: i64 = 0xFFFFFF;

pub fn initial() -> DanmakuSettings {
    let mut settings = DanmakuSettings {
        opacity: 0.8,
        opacity_percent: 0,
        supersampling: true,
        font_size: 0.45,
        font_points: String::new(),
        speed: 0.5,
        scroll_seconds: String::new(),
        delay: 0.0,
        delay_seconds: String::new(),
        merge: true,
        block_top: false,
        block_bottom: true,
        block_scroll: false,
        random_colors: false,
        outline_width: 1.0,
        shadow_style: DanmakuShadowStyle::Strong,
        shadow_offset: 1.0,
        track_gap_ratio: 0.15,
        allow_stacking: false,
        allow_scroll_overwrite: false,
        max_quantity: 0,
        max_lines_per_mode: 0,
        font_family: String::new(),
        font_file: String::new(),
        block_words: Vec::new(),
        has_block_words: false,
    };
    update_readouts(&mut settings);
    settings
}

/// The composer's colors: the six of [`SEND_COLORS`], then `extra` ones
/// they do not already hold, shown by their hexadecimal code.
pub fn send_colors(extra: &[i64]) -> Vec<DanmakuColorOption> {
    let mut colors: Vec<DanmakuColorOption> = SEND_COLORS
        .iter()
        .map(|&(rgb, label)| DanmakuColorOption {
            rgb,
            label: label.into(),
        })
        .collect();
    for &rgb in extra {
        if (0..=WHITE).contains(&rgb) && colors.iter().all(|color| color.rgb != rgb) {
            colors.push(DanmakuColorOption {
                rgb,
                label: format!("#{rgb:06X}"),
            });
        }
    }
    colors
}

/// `#RRGGBB` or `RRGGBB` as `0xRRGGBB`.
fn parse_hex(text: &str) -> Option<i64> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    i64::from_str_radix(digits, 16).ok()
}

fn font_points(value: f64) -> f64 {
    20.0 + 20.0 * value
}
fn scroll_seconds(value: f64) -> f64 {
    14.0 - 8.0 * value
}

fn update_readouts(settings: &mut DanmakuSettings) {
    settings.opacity_percent = (settings.opacity * 100.0).round() as i64;
    settings.font_points = format!("{:.1}", font_points(settings.font_size));
    settings.scroll_seconds = format!("{:.1}", scroll_seconds(settings.speed));
    settings.delay_seconds = format!("{:.1}", settings.delay.abs());
}

/// The danmaku files next to a video file: its name with `.xml` or
/// `.json` in place of its extension.
fn beside(video: &MediaSource) -> Vec<MediaSource> {
    let url = &video.url;
    if !url.starts_with("file:") {
        return Vec::new();
    }
    let name_at = url.rfind('/').map_or(0, |slash| slash + 1);
    let stem = match url[name_at..].rfind('.') {
        Some(dot) if dot > 0 => &url[..name_at + dot],
        _ => url.as_str(),
    };
    ["xml", "json"]
        .iter()
        .map(|extension| MediaSource::new(format!("{stem}.{extension}")))
        .collect()
}

impl ErikaEngine {
    /// liberika's terms for the settings: the size slider from 20 to 40
    /// points (30 in the middle, liberika's own), the speed from 14 seconds
    /// across down to 6.
    pub(super) fn danmaku_config(&self) -> DanmakuConfig {
        let settings = &self.state.danmaku_settings;
        let mut block_words: Vec<String> = settings
            .block_words
            .iter()
            .map(|item| item.word.clone())
            .collect();
        for word in self.plugins.block_words() {
            if !word.is_empty() && !block_words.iter().any(|existing| existing == &word) {
                block_words.push(word);
            }
        }
        DanmakuConfig {
            enabled: self.state.features.danmaku && self.state.preferences.show_danmaku,
            supersampling: settings.supersampling,
            opacity: settings.opacity,
            font_size: font_points(settings.font_size),
            area: match self.state.preferences.danmaku_area {
                DanmakuArea::Quarter => 0.25,
                DanmakuArea::Half => 0.5,
                DanmakuArea::Full => 1.0,
            },
            scroll_seconds: scroll_seconds(settings.speed),
            delay: settings.delay,
            merge: settings.merge,
            block_top: settings.block_top,
            block_bottom: settings.block_bottom,
            block_scroll: settings.block_scroll,
            random_colors: settings.random_colors,
            outline_width: settings.outline_width,
            shadow_style: settings.shadow_style.clone(),
            shadow_offset: settings.shadow_offset,
            track_gap_ratio: settings.track_gap_ratio,
            font_family: settings.font_family.clone(),
            font_file: settings.font_file.clone(),
            allow_stacking: settings.allow_stacking,
            allow_scroll_overwrite: settings.allow_scroll_overwrite,
            max_quantity: (settings.max_quantity > 0).then(|| settings.max_quantity as u32),
            max_lines_per_mode: (settings.max_lines_per_mode > 0)
                .then(|| settings.max_lines_per_mode as u32),
            block_words,
        }
    }

    /// Hand the settings to the kernel.
    pub(super) fn apply_danmaku(&self) {
        if let Some(kernel) = self.kernel.as_ref().filter(|kernel| kernel.ready()) {
            kernel.set_danmaku(&self.danmaku_config());
        }
    }

    /// Recognition's timing correction and the user's adjustment stay distinct.
    /// Loading a file must not overwrite the user's default for unbound tracks.
    pub(super) fn set_file_danmaku(&mut self, binding: erika_catalog::DanmakuBinding) -> bool {
        let changed = self.danmaku_binding.as_ref().is_none_or(|previous| {
            previous.file != binding.file || previous.reference != binding.reference
        });
        if changed {
            // Invalidate replies even when the new track cannot be fetched yet.
            // Offset/revision edits alone do not replace the track or its requests.
            self.danmaku_generation += 1;
            self.state.player.sending_danmaku = false;
        }
        self.state.danmaku_settings.delay = binding.shift_seconds + binding.user_shift_seconds;
        self.danmaku_binding = Some(binding);
        update_readouts(&mut self.state.danmaku_settings);
        self.apply_danmaku();
        changed
    }

    pub(super) fn reset_file_danmaku(&mut self) {
        if self.danmaku_binding.take().is_some() {
            self.danmaku_generation += 1;
            self.state.player.sending_danmaku = false;
        }
        self.episode_playing = None;
        self.state.danmaku_settings.delay = self
            .db
            .setting("danmaku.delay")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .unwrap_or(0.0)
            .clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
        update_readouts(&mut self.state.danmaku_settings);
    }

    /// Translate the video clock back to the source's clock; never fabricate
    /// time zero when the video has not reached this comment track yet.
    pub(super) fn online_danmaku_time(&self) -> Result<f64, CommandError> {
        let time = self.state.elapsed - self.state.danmaku_settings.delay;
        if !time.is_finite() || time < 0.0 {
            return Err(CommandError::new(
                "invalid_comment_time",
                "视频尚未到达这条弹幕轨道的起点",
            ));
        }
        Ok(time)
    }

    pub(super) fn danmaku_number(&mut self, key: &str, value: f64) -> Result<(), CommandError> {
        if !value.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        if key == "delay" {
            if let Some(mut binding) = self.danmaku_binding.clone() {
                binding.user_shift_seconds =
                    (value - binding.shift_seconds).clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
                let saved = self
                    .db
                    .catalog_set_danmaku(&binding)
                    .map_err(|e| CommandError::new(e.code, e.message))?;
                self.set_file_danmaku(saved);
                return Ok(());
            }
        }
        let settings = &mut self.state.danmaku_settings;
        let persisted = match key {
            "opacity" => {
                settings.opacity = value.clamp(0.0, 1.0);
                value
            }
            "font_size" => {
                settings.font_size = value.clamp(0.0, 1.0);
                value
            }
            "speed" => {
                settings.speed = value.clamp(0.0, 1.0);
                value
            }
            "delay" => {
                settings.delay = value.clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
                value
            }
            "outline_width" => {
                settings.outline_width = value.clamp(0.0, 6.0);
                settings.outline_width
            }
            "shadow_offset" => {
                settings.shadow_offset = value.clamp(0.0, 6.0);
                settings.shadow_offset
            }
            "track_gap_ratio" => {
                settings.track_gap_ratio = value.clamp(0.0, 1.0);
                settings.track_gap_ratio
            }
            _ => {
                return Err(CommandError::new(
                    "unknown_danmaku_option",
                    "unknown danmaku option",
                ));
            }
        };
        self.db
            .set_setting(&format!("danmaku.{key}"), Some(&persisted.to_string()));
        update_readouts(settings);
        self.apply_danmaku();
        if matches!(key, "opacity" | "font_size" | "speed" | "track_gap_ratio")
            && self.active_danmaku_engine().is_some()
        {
            self.reapply_active_danmaku_engine();
        }
        Ok(())
    }

    pub(super) fn danmaku_switch(&mut self, key: &str, value: bool) -> Result<(), CommandError> {
        let settings = &mut self.state.danmaku_settings;
        match key {
            "supersampling" => {
                settings.supersampling = value;
                self.db.set_setting(
                    "danmaku_supersampling",
                    Some(if value { "true" } else { "false" }),
                );
            }
            "merge" => settings.merge = value,
            "block_top" => settings.block_top = value,
            "block_bottom" => settings.block_bottom = value,
            "block_scroll" => settings.block_scroll = value,
            "random_colors" => settings.random_colors = value,
            "allow_stacking" => settings.allow_stacking = value,
            "allow_scroll_overwrite" => settings.allow_scroll_overwrite = value,
            _ => {
                return Err(CommandError::new(
                    "unknown_danmaku_option",
                    "unknown danmaku option",
                ));
            }
        }
        self.db.set_setting(
            &format!("danmaku.{key}"),
            Some(if value { "true" } else { "false" }),
        );
        self.apply_danmaku();
        if matches!(key, "block_top" | "block_bottom" | "block_scroll")
            && self.active_danmaku_engine().is_some()
        {
            self.reapply_active_danmaku_engine();
        }
        Ok(())
    }

    pub(super) fn set_danmaku_shadow(&mut self, style: DanmakuShadowStyle) {
        self.db
            .set_setting("danmaku.shadow_style", Some(&format!("{style:?}")));
        self.state.danmaku_settings.shadow_style = style;
        self.apply_danmaku();
    }

    pub(super) fn set_danmaku_density_limits(
        &mut self,
        max_quantity: i64,
        max_lines_per_mode: i64,
    ) {
        let max_quantity = max_quantity.clamp(0, 1000);
        let max_lines_per_mode = max_lines_per_mode.clamp(0, 100);
        self.state.danmaku_settings.max_quantity = max_quantity;
        self.state.danmaku_settings.max_lines_per_mode = max_lines_per_mode;
        self.db
            .set_setting("danmaku.max_quantity", Some(&max_quantity.to_string()));
        self.db.set_setting(
            "danmaku.max_lines_per_mode",
            Some(&max_lines_per_mode.to_string()),
        );
        self.apply_danmaku();
        if self.active_danmaku_engine().is_some() {
            self.reapply_active_danmaku_engine();
        }
    }

    pub(super) fn set_danmaku_font_family(&mut self, family: String) {
        let family = family.trim().to_string();
        self.state.danmaku_settings.font_family = family.clone();
        self.db.set_setting(
            "danmaku.font_family",
            (!family.is_empty()).then_some(family.as_str()),
        );
        self.apply_danmaku();
    }

    pub(super) fn attach_danmaku_font_file(&mut self, source: &MediaSource) {
        let file_name = self.source_name(source);
        let path_str = bern::files::file_path(&source.url)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| source.url.trim().to_string());
        self.state.danmaku_settings.font_file = path_str.clone();
        self.db.set_setting(
            "danmaku.font_file",
            (!path_str.is_empty()).then_some(path_str.as_str()),
        );
        self.apply_danmaku();
        self.notify(Notice::DanmakuFontLoaded { file: file_name });
    }

    pub(super) fn clear_danmaku_custom_font(&mut self) {
        self.state.danmaku_settings.font_family.clear();
        self.state.danmaku_settings.font_file.clear();
        self.db.set_setting("danmaku.font_family", None);
        self.db.set_setting("danmaku.font_file", None);
        self.apply_danmaku();
        self.notify(Notice::DanmakuFontCleared);
    }

    pub(super) fn add_block_word(&mut self, word: String) {
        let word = word.trim().to_string();
        if word.is_empty() {
            return;
        }
        let words = &mut self.state.danmaku_settings.block_words;
        if !words.iter().any(|existing| existing.word == word) {
            words.push(DanmakuBlockWord { word });
            self.state.danmaku_settings.has_block_words = !words.is_empty();
            self.save_block_words();
            self.apply_danmaku();
            if self.active_danmaku_engine().is_some() {
                self.reapply_active_danmaku_engine();
            }
        }
    }

    pub(super) fn remove_block_word(&mut self, word: String) {
        let word = word.trim();
        let words = &mut self.state.danmaku_settings.block_words;
        let before = words.len();
        words.retain(|existing| existing.word != word);
        if words.len() != before {
            self.state.danmaku_settings.has_block_words = !words.is_empty();
            self.save_block_words();
            self.apply_danmaku();
            if self.active_danmaku_engine().is_some() {
                self.reapply_active_danmaku_engine();
            }
        }
    }

    fn save_block_words(&self) {
        let words: Vec<&str> = self
            .state
            .danmaku_settings
            .block_words
            .iter()
            .map(|item| item.word.as_str())
            .collect();
        if words.is_empty() {
            self.db.set_setting("danmaku.block_words", None);
        } else if let Ok(json) = serde_json::to_string(&words) {
            self.db.set_setting("danmaku.block_words", Some(&json));
        }
    }

    pub(super) fn danmaku_track_enabled(&mut self, id: i64, enabled: bool) {
        if let Some(track) = self
            .state
            .player
            .danmaku_tracks
            .iter_mut()
            .find(|track| track.id == id)
        {
            track.enabled = enabled;
        }
        if let Some(kernel) = self.kernel() {
            kernel.set_danmaku_track_enabled(id, enabled);
        }
    }

    pub(super) fn danmaku_track_shift_offset(
        &mut self,
        id: i64,
        seconds: f64,
    ) -> Result<(), CommandError> {
        if !seconds.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        let next = if let Some(track) = self
            .state
            .player
            .danmaku_tracks
            .iter_mut()
            .find(|track| track.id == id)
        {
            let next = ((track.offset_seconds + seconds) * 10.0).round() / 10.0;
            let next = next.clamp(-OFFSET_LIMIT, OFFSET_LIMIT);
            track.offset_seconds = next;
            track.offset_text = crate::player::format_signed_seconds(next);
            next
        } else {
            ((seconds) * 10.0).round() / 10.0
        };
        if let Some(kernel) = self.kernel() {
            kernel.set_danmaku_track_offset(id, next);
        }
        Ok(())
    }

    pub(super) fn danmaku_track_remove(&mut self, id: i64) {
        self.state
            .player
            .danmaku_tracks
            .retain(|track| track.id != id);
        self.state.player.has_danmaku_tracks = !self.state.player.danmaku_tracks.is_empty();
        if let Some(kernel) = self.kernel() {
            kernel.remove_danmaku_track(id);
        }
    }

    /// Show danmaku `seconds` later than their own time; negative is earlier.
    pub(super) fn set_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.danmaku_number("delay", seconds)
    }

    pub(super) fn shift_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        if !seconds.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        // Tenths, so repeated steps never show 4.999… on the readout.
        let offset = ((self.state.danmaku_settings.delay + seconds) * 10.0).round() / 10.0;
        self.set_offset(offset)
    }

    pub(super) fn set_send_color(&mut self, rgb: i64) -> Result<(), CommandError> {
        if !(0..=WHITE).contains(&rgb) {
            return Err(CommandError::new(
                "invalid_color",
                "颜色需要是 0x000000 到 0xFFFFFF 之间的 RGB 值",
            ));
        }
        self.state.player.danmaku_color = rgb;
        Ok(())
    }

    pub(super) fn set_send_color_hex(&mut self, hex: &str) -> Result<(), CommandError> {
        let rgb = parse_hex(hex).ok_or_else(|| {
            CommandError::new("invalid_color", "请输入六位十六进制颜色，例如 #FFCC00")
        })?;
        self.set_send_color(rgb)
    }

    /// For the plugin system: the composer offers its six colors and then
    /// `colors` (`0xRRGGBB`, those out of range or already offered are
    /// left out), and shows a hexadecimal color field when `hex_input`.
    /// Each call replaces what the previous one added, so
    /// `set_plugin_danmaku_colors(&[], false)` restores the composer; a
    /// chosen color that is no longer offered falls back to white.
    pub fn set_plugin_danmaku_colors(&mut self, colors: &[i64], hex_input: bool) {
        let player = &mut self.state.player;
        player.danmaku_colors = send_colors(colors);
        player.danmaku_hex_input = hex_input;
        if !hex_input
            && player
                .danmaku_colors
                .iter()
                .all(|color| color.rgb != player.danmaku_color)
        {
            player.danmaku_color = WHITE;
        }
    }

    /// Show the comments of `source` over what plays, and say so.
    pub(super) fn mount_danmaku_file(&mut self, source: &MediaSource) {
        let file = self.source_name(&source);
        let Some(kernel) = self
            .kernel
            .clone()
            .filter(|kernel| kernel.ready() && self.state.video)
        else {
            self.notify(Notice::DanmakuNeedsVideo);
            return;
        };
        if kernel.mount_danmaku_file(&source.url, &file) {
            return;
        }
        match read_text(source).and_then(|contents| self.load_danmaku(&kernel, &file, &contents)) {
            Ok(count) => {
                self.add_danmaku_source(file.clone(), count);
                self.notify(Notice::DanmakuMounted {
                    file,
                    count: count as i64,
                });
            }
            Err(_) => self.notify(Notice::DanmakuUnreadable { file }),
        }
    }

    /// Show the danmaku files that sit beside a video file, quietly.
    pub(super) fn mount_danmaku_beside(&mut self, video: &MediaSource) {
        let Some(kernel) = self.kernel.clone().filter(|kernel| kernel.ready()) else {
            return;
        };
        for source in beside(video) {
            let Ok(contents) = read_text(&source) else {
                continue;
            };
            let file = self.source_name(&source);
            if let Ok(count) = self.load_danmaku(&kernel, &file, &contents) {
                self.add_danmaku_source(file, count);
            }
        }
    }

    pub(super) fn add_danmaku_source(&mut self, file: String, count: usize) {
        self.danmaku_sources.insert(file, count);
        self.state.player.danmaku_source = self
            .danmaku_sources
            .keys()
            .cloned()
            .collect::<Vec<_>>()
            .join("、");
        self.state.player.danmaku_count = self.danmaku_sources.values().sum::<usize>() as i64;
    }

    /// Show the user's comment over what plays, in `rgb`, framed as theirs.
    pub(super) fn send_own_danmaku(&mut self, text: &str, rgb: i64) {
        let text: String = text.trim().chars().take(40).collect();
        if text.is_empty() || !self.state.video {
            return;
        }
        if let Some(kernel) = self.kernel.as_ref().filter(|kernel| kernel.ready()) {
            kernel.send_danmaku(&text, rgb.clamp(0, WHITE) as u32);
        }
    }
}

/// A danmaku file's text.
fn read_text(source: &MediaSource) -> Result<String, String> {
    let file = source.open().map_err(|error| error.message)?;
    let mut bytes = Vec::new();
    file.take(LARGEST)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danmaku_beside_a_video_share_its_name() {
        let names: Vec<String> = beside(&MediaSource::new("file:///Videos/%E5%BD%B1.%201.mkv"))
            .into_iter()
            .map(|source| source.url)
            .collect();
        assert_eq!(
            names,
            [
                "file:///Videos/%E5%BD%B1.%201.xml",
                "file:///Videos/%E5%BD%B1.%201.json"
            ]
        );
        assert!(beside(&MediaSource::new("https://example.com/a.mp4")).is_empty());
    }

    #[test]
    fn hex_colors_read_with_or_without_the_hash() {
        assert_eq!(parse_hex("#ffcc00"), Some(0xFFCC00));
        assert_eq!(parse_hex(" 4266BE "), Some(0x4266BE));
        assert_eq!(parse_hex("#fff"), None);
        assert_eq!(parse_hex("#GGGGGG"), None);
        assert_eq!(parse_hex("+12345"), None);
    }

    #[test]
    fn plugins_add_colors_after_the_six() {
        let colors = send_colors(&[0xFFFFFF, 0x89D5FF, -1, 0x1000000]);
        let labels: Vec<_> = colors.iter().map(|color| color.label.as_str()).collect();
        assert_eq!(labels, ["⚪", "⚫", "🟡", "🟢", "🔴", "🔵", "#89D5FF"]);
    }
}
