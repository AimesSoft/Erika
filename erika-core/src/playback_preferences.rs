//! Durable playback options; live renderer state and media tracks are not saved.
use super::*;

impl ErikaEngine {
    pub(super) fn restore_playback_preferences(&mut self) {
        use erika::Commands;
        for key in [
            "remember_position",
            "hardware_decode",
            "show_danmaku",
            "auto_match",
            "load_danmaku_before_play",
            "reduce_motion",
            "merge_seasons",
            "library_sources_only",
            "screenshot_with_danmaku",
        ] {
            if let Some(value) = self.db.setting(key).and_then(|v| v.parse().ok()) {
                let _ = self.set_preference(key.into(), value);
            }
        }
        self.state.preferences.hdr_output = match self.db.setting("playback.hdr_output").as_deref()
        {
            Some("Sdr") => HdrOutputMode::Sdr,
            _ => HdrOutputMode::Auto,
        };
        self.state.preferences.decode_backend =
            match self.db.setting("playback.decode_backend").as_deref() {
                Some("Software") => DecodeBackend::Software,
                Some("Cuda") => DecodeBackend::Cuda,
                Some("Vaapi") => DecodeBackend::Vaapi,
                Some("MediaCodec") => DecodeBackend::MediaCodec,
                Some("MediaCodecByteBuffer") => DecodeBackend::MediaCodecByteBuffer,
                _ => DecodeBackend::Auto,
            };
        self.state.preferences.renderer_backend =
            match self.db.setting("playback.renderer_backend").as_deref() {
                Some("PlatformNative") => RendererBackend::PlatformNative,
                Some("Wgpu") => RendererBackend::Wgpu,
                _ => RendererBackend::Auto,
            };
        self.state.preferences.gpu_adapter = self
            .db
            .setting("playback.gpu_adapter")
            .filter(|v| v.trim().parse::<u64>().is_ok())
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|| "0".into());
        self.state.preferences.http_proxy = self
            .db
            .setting("network.http_proxy")
            .and_then(|raw| crate::player::validate_http_proxy(&raw).ok())
            .unwrap_or_default();
        self.state.preferences.http_read_ahead_mb = self
            .db
            .setting("network.http_read_ahead_mb")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 256);
        self.state.preferences.http_back_buffer_mb = self
            .db
            .setting("network.http_back_buffer_mb")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 512);

        for key in ["volume", "subtitle_size"] {
            if let Some(value) = self
                .db
                .setting(&format!("player.{key}"))
                .and_then(|v| v.parse().ok())
            {
                let _ = self.player_number(key, value);
            }
        }
        self.state.player.muted = self
            .db
            .setting("player.muted")
            .and_then(|v| v.parse().ok())
            .unwrap_or(false);
        self.state.player.gif_duration_seconds = self
            .db
            .setting("player.gif_duration_seconds")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(5)
            .clamp(1, 30);
        self.state.player.gif_quality = match self.db.setting("player.gif_quality").as_deref() {
            Some("High") => GifQuality::High,
            _ => GifQuality::Normal,
        };

        let style = &mut self.state.player.subtitle_style;
        style.color = match self.db.setting("subtitle.color").as_deref() {
            Some("White") => SubtitleColor::White,
            Some("Yellow") => SubtitleColor::Yellow,
            Some("Cyan") => SubtitleColor::Cyan,
            Some("Green") => SubtitleColor::Green,
            _ => SubtitleColor::Default,
        };
        style.outline_width = self
            .db
            .setting("subtitle.outline_width")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(2.0)
            .clamp(0.0, 10.0);
        style.shadow_depth = self
            .db
            .setting("subtitle.shadow_depth")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
            .clamp(0.0, 10.0);
        style.alignment = match self.db.setting("subtitle.alignment").as_deref() {
            Some("Bottom") => SubtitleAlignment::Bottom,
            Some("Top") => SubtitleAlignment::Top,
            _ => SubtitleAlignment::Default,
        };
        style.margin_vertical = self
            .db
            .setting("subtitle.margin_vertical")
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(54.0)
            .round()
            .clamp(0.0, 400.0);
        style.bold = self
            .db
            .setting("subtitle.bold")
            .and_then(|v| v.parse().ok())
            .unwrap_or(false);
        style.font_family = self
            .db
            .setting("subtitle.font_family")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        style.font_file = self
            .db
            .setting("subtitle.font_file")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        style.override_ass = self
            .db
            .setting("subtitle.override_ass")
            .and_then(|v| v.parse().ok())
            .unwrap_or(false);

        for key in [
            "opacity",
            "font_size",
            "speed",
            "delay",
            "outline_width",
            "shadow_offset",
            "track_gap_ratio",
        ] {
            if let Some(value) = self
                .db
                .setting(&format!("danmaku.{key}"))
                .and_then(|v| v.parse().ok())
            {
                let _ = self.danmaku_number(key, value);
            }
        }
        for key in [
            "merge",
            "block_top",
            "block_bottom",
            "block_scroll",
            "random_colors",
            "allow_stacking",
            "allow_scroll_overwrite",
        ] {
            if let Some(value) = self
                .db
                .setting(&format!("danmaku.{key}"))
                .and_then(|v| v.parse().ok())
            {
                let _ = self.danmaku_switch(key, value);
            }
        }
        self.state.danmaku_settings.shadow_style =
            match self.db.setting("danmaku.shadow_style").as_deref() {
                Some("None") => DanmakuShadowStyle::None,
                Some("Soft") => DanmakuShadowStyle::Soft,
                Some("Medium") => DanmakuShadowStyle::Medium,
                _ => DanmakuShadowStyle::Strong,
            };
        self.state.danmaku_settings.max_quantity = self
            .db
            .setting("danmaku.max_quantity")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 1000);
        self.state.danmaku_settings.max_lines_per_mode = self
            .db
            .setting("danmaku.max_lines_per_mode")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 100);
        self.state.danmaku_settings.font_family = self
            .db
            .setting("danmaku.font_family")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        self.state.danmaku_settings.font_file = self
            .db
            .setting("danmaku.font_file")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        self.state.danmaku_settings.block_words = self
            .db
            .setting("danmaku.block_words")
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|list| {
                list.into_iter()
                    .map(|w| w.trim().to_string())
                    .filter(|w| !w.is_empty())
                    .map(|word| DanmakuBlockWord { word })
                    .collect()
            })
            .unwrap_or_default();
        self.state.danmaku_settings.has_block_words =
            !self.state.danmaku_settings.block_words.is_empty();

        self.state.preferences.speed = match self.db.setting("playback.speed").as_deref() {
            Some("Half") => PlaybackSpeed::Half,
            Some("Slow") => PlaybackSpeed::Slow,
            Some("Fast") => PlaybackSpeed::Fast,
            Some("Faster") => PlaybackSpeed::Faster,
            Some("Double") => PlaybackSpeed::Double,
            _ => PlaybackSpeed::Normal,
        };
        self.state.preferences.danmaku_area = match self.db.setting("danmaku.area").as_deref() {
            Some("Quarter") => DanmakuArea::Quarter,
            Some("Full") => DanmakuArea::Full,
            _ => DanmakuArea::Half,
        };
        self.state.danmaku_engine = self
            .db
            .setting("danmaku.engine")
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        self.state.player.enhancement = crate::enhance::migrate_saved_enhancement(
            self.db.setting("player.enhancement").as_deref(),
        );
        self.state.player.filter = crate::enhance::normalize_id(
            self.db.setting("player.filter").as_deref().unwrap_or("off"),
        );
        let legacy_autoplay_off = self.db.setting("autoplay").as_deref() == Some("false");
        self.state.preferences.playback_end = match self.db.setting("playback.end").as_deref() {
            Some("Pause") | Some("Stop") => PlaybackEnd::Pause,
            Some("Exit") => PlaybackEnd::Exit,
            Some("Next") | None if legacy_autoplay_off => PlaybackEnd::Pause,
            Some("Next") => PlaybackEnd::Next,
            _ if legacy_autoplay_off => PlaybackEnd::Pause,
            _ => PlaybackEnd::Next,
        };
        self.state.preferences.player_back = match self.db.setting("playback.back").as_deref() {
            Some("Close") => PlayerBackAction::Close,
            _ => PlayerBackAction::Minimize,
        };
        self.apply_engine_config();
        self.apply_subtitle_style();
        self.apply_danmaku();
    }
}
