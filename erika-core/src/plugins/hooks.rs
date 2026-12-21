//! Where plugins hand results back: the comments a load passes along them,
//! links they resolve, folders they suggest, and episodes they mark.

use super::Plugins;
use super::runtime::Purpose;
use crate::ErikaEngine;
use crate::kernel::Kernel;
use bern::media::MediaSource;
use erika_protocol::erika::FolderSuggestion;
use liberika_plugin::{BlockList, Comment, CommentKind};
use serde_json::{Value, json};
use std::sync::Arc;

/// A track of comments: as loaded, and as the plugins left it.
pub(crate) struct Track {
    loaded: Vec<Comment>,
    processed: Vec<Comment>,
}

/// An in-flight JavaScript danmaku engine render request (`pluginRenderDanmaku`).
pub(crate) struct PendingDanmakuRender {
    pub plugin_id: String,
    pub track: String,
    pub revision: u64,
}

/// A track passing along the plugins that modify danmaku.
pub(crate) struct Chain {
    track: String,
    order: Vec<String>,
    index: usize,
    comments: Vec<Comment>,
    tag: u64,
    replaced: bool,
}

/// The comments of `contents` as plugins see them: liberika reads any
/// danmaku file where it is linked, JSON is read elsewhere.
fn comments_of(contents: &str) -> Option<Vec<Comment>> {
    #[cfg(liberika_kernel)]
    {
        let timeline = liberika::danmaku::DanmakuTimeline::parse_auto(contents).ok()?;
        Some(liberika::plugin::comments(&timeline))
    }
    #[cfg(not(liberika_kernel))]
    {
        let value: Value = serde_json::from_str(contents).ok()?;
        let list = match &value {
            Value::Array(list) => list,
            other => other.get("comments")?.as_array()?,
        };
        Some(list.iter().filter_map(Comment::from_value).collect())
    }
}

fn filtered_comments(engine: &ErikaEngine, name: &str) -> Option<Vec<Comment>> {
    let track = engine.plugins.tracks.get(name)?;
    let mut words = engine.plugins.block_words();
    for item in &engine.state.danmaku_settings.block_words {
        if !item.word.is_empty() && !words.iter().any(|w| w == &item.word) {
            words.push(item.word.clone());
        }
    }
    let list = BlockList::new(words);
    Some(
        track
            .processed
            .iter()
            .filter(|comment| !list.blocks(&comment.content))
            .cloned()
            .collect(),
    )
}

/// Escape XML text content matching `liberika::danmaku::decode_xml_entities`.
fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn parse_mode7_color(value: Option<&Value>) -> u32 {
    match value {
        Some(Value::Number(n)) => n
            .as_u64()
            .map(|v| (v as u32) & 0xFF_FFFF)
            .unwrap_or(0xFF_FFFF),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if let Some(hex) = trimmed.strip_prefix('#') {
                u32::from_str_radix(hex, 16)
                    .map(|v| v & 0xFF_FFFF)
                    .unwrap_or(0xFF_FFFF)
            } else {
                trimmed
                    .parse::<u32>()
                    .map(|v| v & 0xFF_FFFF)
                    .unwrap_or(0xFF_FFFF)
            }
        }
        _ => 0xFF_FFFF,
    }
}

/// Serialize `pluginRenderDanmaku` output `{ items: [...] }` into standard
/// Bilibili Mode 7 XML (`source_date = 1700000000`, `MODE7_BASE_NEW = 862x568`)
/// that `liberika`'s GPU danmaku renderer draws natively.
pub(crate) fn serialize_mode7_xml(value: &Value) -> Result<(String, usize), String> {
    let list = value
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or_else(|| "弹幕引擎返回值缺少 items 数组".to_string())?;
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?><i>");
    let mut count = 0usize;
    for (index, item) in list.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let text = obj
            .get("text")
            .or_else(|| obj.get("content"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        let num = |key: &str| -> Option<f64> {
            match obj.get(key)? {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.trim().parse().ok(),
                _ => None,
            }
            .filter(|v| v.is_finite())
        };
        let time = num("time").unwrap_or(0.0).max(0.0);
        let Some(x1) = num("x1") else { continue };
        let Some(y1) = num("y1") else { continue };
        let x2 = num("x2").unwrap_or(x1);
        let y2 = num("y2").unwrap_or(y1);
        let duration = num("duration").unwrap_or(5.0).clamp(0.1, 60.0);
        let duration_ms = (duration * 1000.0).round().max(100.0) as i64;
        let font_size = num("fontSize").unwrap_or(25.0).clamp(1.0, 200.0);
        let color = parse_mode7_color(obj.get("color"));
        let alpha_from = num("alphaFrom").unwrap_or(1.0).clamp(0.0, 1.0);
        let alpha_to = num("alphaTo").unwrap_or(alpha_from).clamp(0.0, 1.0);
        let payload = json!([
            x1,
            y1,
            format!("{alpha_from:.2}-{alpha_to:.2}"),
            duration,
            text,
            0,
            0,
            x2,
            y2,
            duration_ms,
            0
        ]);
        let escaped = xml_escape(&payload.to_string());
        let id = index + 1;
        use std::fmt::Write;
        let _ = write!(
            xml,
            "<d p=\"{time:.3},7,{font_size:.1},{color},1700000000,0,0,{id}\">{escaped}</d>"
        );
        count += 1;
    }
    xml.push_str("</i>");
    Ok((xml, count))
}

/// Show track `name` as the plugins left it, without what the block lists
/// name; how many comments show.
fn show_track(kernel: &Arc<dyn Kernel>, plugins: &Plugins, name: &str) -> Result<usize, String> {
    let Some(track) = plugins.tracks.get(name) else {
        return Ok(0);
    };
    let list = BlockList::new(plugins.block_words());
    let shown: Vec<Comment> = track
        .processed
        .iter()
        .filter(|comment| !list.blocks(&comment.content))
        .cloned()
        .collect();
    kernel.add_danmaku(name, &liberika_plugin::comments_json(&shown).to_string())
}

/// When each comment shown plays, across the tracks: what the plugins
/// left, without what the block lists hide.
pub(super) fn shown_times(plugins: &Plugins) -> Vec<f64> {
    let list = BlockList::new(plugins.block_words());
    plugins
        .tracks
        .values()
        .flat_map(|track| &track.processed)
        .filter(|comment| !list.blocks(&comment.content))
        .map(|comment| comment.time)
        .collect()
}

impl ErikaEngine {
    /// A hook's evaluation answered with `value`.
    pub(super) fn plugin_hook_answered(
        &mut self,
        id: &str,
        purpose: Purpose,
        value: Option<Value>,
        error: Option<String>,
    ) {
        if let Some(error) = &error
            && !matches!(purpose, Purpose::Resolve(_))
        {
            eprintln!("erika: plugin {id}: {error}");
        }
        match purpose {
            Purpose::Suggest(tag) if tag == self.plugins.suggesting => self.take_suggestions(value),
            Purpose::Resolve(tag) => {
                let sid = self
                    .plugins
                    .resolution
                    .as_ref()
                    .and_then(|r| r.session_id.clone());
                self.with_session(sid.as_deref(), |engine| {
                    engine.resolver_answered(id, tag, value, error);
                });
            }
            Purpose::Danmaku(tag) => self.chain_answered(id, tag),
            Purpose::DanmakuRender(tag) => self.danmaku_render_answered(id, tag, value, error),
            Purpose::ResourceSearch(tag) => self.resource_search_answered(id, tag, value, error),
            Purpose::Tool(tag) => self.plugin_tool_answered(id, tag, value, error),
            _ => {}
        }
    }

    /// Ask the enabled plugins where the torrent `name` should go, lazily
    /// starting any dormant download-suggestion plugins on demand.
    pub(crate) fn suggest_download_folders(&mut self, name: &str) {
        self.plugins.next_tag += 1;
        let tag = self.plugins.next_tag;
        self.plugins.suggesting = tag;
        self.plugins.pending_suggest = None;
        self.state.download_suggestions.clear();
        self.state.has_download_suggestions = false;
        let torrent = serde_json::json!({ "name": name });
        let running: Vec<String> = self.plugins.running();
        let mut dormant = std::collections::HashSet::new();
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                let id = &plugin.pack.id;
                if self.plugins.enabled(id)
                    && plugin.pack.unsupported().is_empty()
                    && plugin.wants_download_suggestions()
                    && (!plugin.loaded || !self.plugins.runtimes.contains_key(id))
                {
                    dormant.insert(id.clone());
                }
            }
        }
        for id in running {
            if dormant.contains(&id) {
                continue;
            }
            let snapshot = self.plugin_snapshot(&id);
            self.plugins.invoke(
                &id,
                "downloadSuggestions",
                Some(&torrent),
                &snapshot,
                tag,
                Purpose::Suggest(tag),
            );
        }
        if !dormant.is_empty() {
            let to_start: Vec<String> = dormant.iter().cloned().collect();
            self.plugins.pending_suggest = Some((tag, name.to_string(), dormant));
            for id in to_start {
                self.start_runtime(&id);
            }
        }
    }

    /// `[{ title, folder }]`: folders that exist, each once.
    fn take_suggestions(&mut self, value: Option<Value>) {
        let Some(list) = value.as_ref().and_then(Value::as_array) else {
            return;
        };
        for item in list {
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim();
            let Some(folder) = item.get("folder").and_then(Value::as_str) else {
                continue;
            };
            let path = std::path::Path::new(folder);
            let known = self
                .state
                .download_suggestions
                .iter()
                .any(|suggestion| suggestion.id == folder);
            if known || !path.is_dir() {
                continue;
            }
            let title = if title.is_empty() {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default()
            } else {
                title.to_string()
            };
            self.state.download_suggestions.push(FolderSuggestion {
                id: folder.to_string(),
                title,
                folder: MediaSource::file(path),
            });
        }
        self.state.has_download_suggestions = !self.state.download_suggestions.is_empty();
    }

    /// A new video: the comments of the last one go.
    pub(crate) fn plugins_new_video(&mut self) {
        self.plugins.tracks.clear();
        self.plugins.last_track.clear();
        self.plugins.chain = None;
        self.plugins.waiting_tracks.clear();
        self.plugins.waiting_tracks.shrink_to_fit();
        self.plugins.danmaku_renders.clear();
        self.plugins.pending_danmaku_fetch = None;
        self.refresh_danmaku_density();
    }

    /// Mount a danmaku track provided by a plugin (`danmaku.addTrack` or
    /// `url.resolve`'s `danmakuUrl` / `danmakuXml`).
    pub(super) fn add_plugin_danmaku_track(&mut self, name: &str, contents: &str) {
        if !self.state.video {
            return;
        }
        let Some(kernel) = self.kernel() else {
            return;
        };
        if let Ok(count) = self.load_danmaku(&kernel, name, contents) {
            self.add_danmaku_source(name.to_string(), count);
        }
    }

    /// Show `contents`, a danmaku file or the JSON liberika reads, as the
    /// track `name`: what the block lists name stays hidden, and the plugins
    /// that modify danmaku see the comments in turn (`danmakuLoaded`), each
    /// what the one before left, and may replace them.
    pub(crate) fn load_danmaku(
        &mut self,
        kernel: &Arc<dyn Kernel>,
        name: &str,
        contents: &str,
    ) -> Result<usize, String> {
        self.ensure_playback_plugins();
        // What reads as no comments goes to the kernel as it is, which
        // knows more ways to read a file.
        let Some(comments) = comments_of(contents).filter(|comments| !comments.is_empty()) else {
            return kernel.add_danmaku(name, contents);
        };
        self.plugins.tracks.insert(
            name.to_string(),
            Track {
                loaded: comments.clone(),
                processed: comments,
            },
        );
        self.plugins.last_track = name.to_string();
        let count = if self.active_danmaku_engine().is_some() {
            filtered_comments(self, name).map_or(0, |items| items.len())
        } else {
            show_track(kernel, &self.plugins, name)?
        };
        self.refresh_danmaku_density();
        self.plugins
            .waiting_tracks
            .retain(|waiting| waiting != name);
        self.plugins.waiting_tracks.push(name.to_string());
        self.next_chain();
        Ok(count)
    }

    /// Pass the next track waiting along the plugins that modify danmaku.
    fn next_chain(&mut self) {
        if self.plugins.chain.is_some() {
            return;
        }
        let order: Vec<String> = self
            .plugins
            .installed
            .iter()
            .filter(|plugin| plugin.loaded && plugin.pack.has("danmaku.modify"))
            .map(|plugin| plugin.pack.id.clone())
            .filter(|id| self.plugins.runtimes.contains_key(id))
            .collect();
        if order.is_empty() {
            let waiting = std::mem::take(&mut self.plugins.waiting_tracks);
            if self.active_danmaku_engine().is_some() {
                for name in waiting {
                    self.render_track_with_engine(&name);
                }
            }
            return;
        }
        while !self.plugins.waiting_tracks.is_empty() {
            let name = self.plugins.waiting_tracks.remove(0);
            let Some(track) = self.plugins.tracks.get(&name) else {
                continue;
            };
            self.plugins.next_tag += 1;
            self.plugins.chain = Some(Chain {
                comments: track.loaded.clone(),
                track: name,
                order,
                index: 0,
                tag: self.plugins.next_tag,
                replaced: false,
            });
            self.ask_chain();
            return;
        }
    }

    fn ask_chain(&mut self) {
        let Some(chain) = &self.plugins.chain else {
            return;
        };
        let (id, tag) = (chain.order[chain.index].clone(), chain.tag);
        let event = json!({
            "name": "danmakuLoaded",
            "data": { "danmaku": liberika_plugin::comments_json(&chain.comments) },
        });
        let snapshot = self.plugin_snapshot(&id);
        self.plugins.invoke(
            &id,
            "onEvent",
            Some(&event),
            &snapshot,
            tag,
            Purpose::Danmaku(tag),
        );
    }

    /// The plugin whose turn it was answered: the next one's turn, or the
    /// track shows what they left.
    fn chain_answered(&mut self, id: &str, tag: u64) {
        let Some(chain) = &mut self.plugins.chain else {
            return;
        };
        if chain.tag != tag || chain.order.get(chain.index).is_none_or(|turn| turn != id) {
            return;
        }
        chain.index += 1;
        if chain.index < chain.order.len() {
            self.ask_chain();
            return;
        }
        let chain = self.plugins.chain.take().expect("a chain");
        if let Some(track) = self.plugins.tracks.get_mut(&chain.track) {
            track.processed = chain.comments;
            if self.active_danmaku_engine().is_some() {
                self.render_track_with_engine(&chain.track);
            } else if chain.replaced {
                self.show_track(&chain.track);
            }
        }
        self.next_chain();
    }

    fn show_track(&mut self, name: &str) {
        if let Some(kernel) = self.kernel().filter(|_| self.state.video)
            && let Ok(count) = show_track(&kernel, &self.plugins, name)
        {
            self.add_danmaku_source(name.to_string(), count);
        }
        self.refresh_danmaku_density();
    }

    /// Render `name` through the active JavaScript danmaku engine, if any,
    /// without re-entering `load_danmaku` or `danmakuLoaded`.
    pub(super) fn render_track_with_engine(&mut self, name: &str) {
        if !self.state.video {
            return;
        }
        let Some((plugin_id, engine_id)) = self.active_danmaku_engine() else {
            self.show_track(name);
            return;
        };
        if !self.plugins.tracks.contains_key(name) {
            return;
        }
        if !self.plugins.runtimes.contains_key(&plugin_id)
            || !self.plugins.find(&plugin_id).is_some_and(|p| p.loaded)
        {
            self.start_runtime(&plugin_id);
            return;
        }
        let shown = filtered_comments(self, name).unwrap_or_default();
        let cfg = self.danmaku_config();
        let scroll_speed = (10.0 / cfg.scroll_seconds.max(1.0)).clamp(0.1, 10.0);
        let items: Vec<Value> = shown
            .iter()
            .map(|c| {
                let [r, g, b] = c.color;
                json!({
                    "time": c.time,
                    "content": c.content,
                    "type": match c.kind {
                        CommentKind::Scroll => "scroll",
                        CommentKind::Top => "top",
                        CommentKind::Bottom => "bottom",
                    },
                    "color": format!("#{:02X}{:02X}{:02X}", r, g, b),
                    "fontSize": cfg.font_size,
                })
            })
            .collect();
        let input = json!({
            "engineId": engine_id,
            "viewport": { "width": 862, "height": 568 },
            "settings": {
                "fontSize": cfg.font_size,
                "opacity": cfg.opacity,
                "displayArea": cfg.area,
                "scrollSpeed": scroll_speed,
                "trackGap": cfg.track_gap_ratio,
                "maxQuantity": cfg.max_quantity.unwrap_or(0),
                "blockTop": cfg.block_top,
                "blockBottom": cfg.block_bottom,
                "blockScroll": cfg.block_scroll,
            },
            "items": items,
        });
        // Cancel any previous in-flight render for the same track.
        let stale: Vec<u64> = self
            .plugins
            .danmaku_renders
            .iter()
            .filter(|(_, p)| p.track == name)
            .map(|(&tag, _)| tag)
            .collect();
        for old_tag in stale {
            self.plugins.danmaku_renders.remove(&old_tag);
            self.plugins.later.remove(&old_tag);
        }
        self.plugins.next_tag += 1;
        let tag = self.plugins.next_tag;
        self.plugins.danmaku_renders.insert(
            tag,
            PendingDanmakuRender {
                plugin_id: plugin_id.clone(),
                track: name.to_string(),
                revision: self.match_revision,
            },
        );
        let snapshot = self.plugin_snapshot(&plugin_id);
        self.plugins.invoke(
            &plugin_id,
            "renderDanmaku",
            Some(&input),
            &snapshot,
            tag,
            Purpose::DanmakuRender(tag),
        );
    }

    fn danmaku_render_answered(
        &mut self,
        id: &str,
        tag: u64,
        value: Option<Value>,
        error: Option<String>,
    ) {
        self.plugins.later.remove(&tag);
        let Some(pending) = self.plugins.danmaku_renders.remove(&tag) else {
            return;
        };
        if pending.plugin_id != id
            || !self.state.video
            || self.match_revision != pending.revision
            || !self
                .active_danmaku_engine()
                .is_some_and(|(plugin_id, _)| plugin_id == id)
        {
            return;
        }
        if let Some(err) = error {
            eprintln!("erika: danmaku engine {id} failed: {err}");
            self.show_track(&pending.track);
            return;
        }
        let value = value.unwrap_or(Value::Null);
        match serialize_mode7_xml(&value) {
            Ok((xml, _)) => {
                if let Some(kernel) = self.kernel().filter(|_| self.state.video) {
                    match kernel.add_danmaku(&pending.track, &xml) {
                        Ok(count) => self.add_danmaku_source(pending.track, count),
                        Err(err) => {
                            eprintln!("erika: danmaku engine {id} xml mount failed: {err}");
                            self.show_track(&pending.track);
                        }
                    }
                }
                self.refresh_danmaku_density();
            }
            Err(err) => {
                eprintln!("erika: danmaku engine {id} output invalid: {err}");
                self.show_track(&pending.track);
            }
        }
    }

    /// Re-apply every loaded danmaku track using the currently selected engine
    /// (native liberika when `""`, or the active `danmaku.renderer` plugin).
    pub(crate) fn reapply_active_danmaku_engine(&mut self) {
        if self.plugins.tracks.is_empty() || !self.state.video {
            return;
        }
        let names: Vec<String> = self.plugins.tracks.keys().cloned().collect();
        if self.active_danmaku_engine().is_some() {
            for name in names {
                self.render_track_with_engine(&name);
            }
        } else {
            self.plugins.danmaku_renders.clear();
            for name in names {
                self.show_track(&name);
            }
        }
    }

    /// Show the comments loaded again, hiding what the block lists name now.
    pub(super) fn reload_plugin_danmaku(&mut self) {
        self.reapply_active_danmaku_engine();
    }

    /// Pass every track along the plugins again, as a plugin came or went.
    pub(super) fn rerun_plugin_danmaku(&mut self) {
        let names: Vec<String> = self.plugins.tracks.keys().cloned().collect();
        self.plugins.chain = None;
        self.plugins.danmaku_renders.clear();
        for name in &names {
            if let Some(track) = self.plugins.tracks.get_mut(name) {
                track.processed = track.loaded.clone();
            }
            if self.active_danmaku_engine().is_none() {
                self.show_track(name);
            }
        }
        self.plugins.waiting_tracks = names;
        self.next_chain();
    }

    /// `danmaku.replace`: in its turn, what the next plugin sees; later, the
    /// comments the last track loaded shows from now on.
    pub(super) fn replace_plugin_danmaku(&mut self, id: &str, comments: Vec<Comment>) {
        if let Some(chain) = &mut self.plugins.chain
            && chain.order.get(chain.index).is_some_and(|turn| turn == id)
        {
            chain.comments = comments;
            chain.replaced = true;
            return;
        }
        let name = self.plugins.last_track.clone();
        if let Some(track) = self.plugins.tracks.get_mut(&name) {
            track.processed = comments;
            if self.active_danmaku_engine().is_some() {
                self.render_track_with_engine(&name);
            } else {
                self.show_track(&name);
            }
        }
    }

    /// What the running plugins add to the danmaku composer and to the
    /// episodes of a show changed.
    pub(super) fn plugin_controls_changed(&mut self) {
        let extensions = self.plugins.extensions();
        let colors: Vec<i64> = extensions
            .colors
            .iter()
            .filter_map(|(_, hex)| i64::from_str_radix(hex.trim_start_matches('#'), 16).ok())
            .collect();
        self.set_plugin_danmaku_colors(&colors, extensions.hex_input);
        #[cfg(feature = "bern-module-anime")]
        if self.plugins.watched_button != extensions.watched_button {
            self.plugins.watched_button = extensions.watched_button;
            erika_anime_protocol::anime::calls::set_episode_marking(extensions.watched_button);
        }
        #[cfg(feature = "bern-module-anime")]
        if self.plugins.hover_glow != extensions.hover_glow {
            self.plugins.hover_glow = extensions.hover_glow;
            erika_anime_protocol::anime::calls::set_hover_glow(extensions.hover_glow);
        }
    }
}
