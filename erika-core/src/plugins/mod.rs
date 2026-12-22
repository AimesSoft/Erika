//! Plugins: Erika plugins the user installs from the market or imports
//! (`.epk` packages or folders holding `pack.json`, the script and `icon.png`,
//! see `pack.rs`), which extend Erika with what they declared they may do.
//!
//! Each enabled plugin runs in a JavaScript context of its own. It cannot
//! call the engine back: before each call the engine hands it what it may
//! read, and afterwards takes the calls it queued (`host.js`). The
//! playback half of the interface, `player` and `danmaku`, is liberika's.

mod catalog;
mod deadline;
mod extensions;
mod hooks;
mod http;
mod links;
mod overlays;
mod pack;
mod runtime;
mod sources;
pub(crate) mod store;
#[cfg(feature = "bern-module-anime")]
mod watched;

pub(crate) use extensions::closed_resource_search;

use crate::{ErikaEngine, in_background, markdown};
use bern::CommandError;
use bern::media::MediaSource;
use erika_protocol::erika::{self, *};
use liberika_plugin::{Call, PlayerState, PlayerStatus};
use pack::Pack;
use runtime::{Purpose, Runtime};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// What the plugins keep between runs: which are on, their settings and
/// storage, and whether one unlocked the downloader.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Saved {
    pub enabled: Vec<String>,
    pub text: BTreeMap<String, BTreeMap<String, String>>,
    pub switches: BTreeMap<String, BTreeMap<String, bool>>,
    pub storage: BTreeMap<String, BTreeMap<String, String>>,
    pub downloader: bool,
}

impl Saved {
    pub fn to_value(&self) -> Value {
        json!({
            "enabled": self.enabled,
            "text": self.text,
            "switches": self.switches,
            "storage": self.storage,
            "downloader": self.downloader,
        })
    }

    pub fn from_value(value: &Value) -> Saved {
        let read = |key: &str| value.get(key).cloned().unwrap_or(Value::Null);
        Saved {
            enabled: serde_json::from_value(read("enabled")).unwrap_or_default(),
            text: serde_json::from_value(read("text")).unwrap_or_default(),
            switches: serde_json::from_value(read("switches")).unwrap_or_default(),
            storage: serde_json::from_value(read("storage")).unwrap_or_default(),
            downloader: value
                .get("downloader")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }

    /// What was kept: in the database, which the account sync carries, or
    /// in the plugins folder where an earlier Erika kept it.
    fn load(db: &erika_store::Db) -> Saved {
        db.extension(EXTENSION)
            .and_then(|text| serde_json::from_str(&text).ok())
            .or_else(|| {
                let path = store::folder()?.join("state.json");
                serde_json::from_slice(&std::fs::read(path).ok()?).ok()
            })
            .map(|value: Value| Saved::from_value(&value))
            .unwrap_or_default()
    }

    fn save(&self, db: &erika_store::Db) {
        db.set_extension(EXTENSION, Some(&self.to_value().to_string()));
    }
}

/// The plugins' part of the database's extensions.
const EXTENSION: &str = "plugins";
/// Cached lightweight plugin metadata (UI entries, block words, static
/// extensions) persisted so cold start can project plugin capabilities without
/// eagerly spawning a Boa JS context for every installed plugin.
const CACHE_EXTENSION: &str = "plugins.cache.v1";

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Zero-Boa static capability hints scanned from `pack.json` and `main.js` on
/// the background scan thread so even the very first cold boot (before
/// `plugins.cache.v1` exists) knows which trigger wakes each plugin.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct StaticHints {
    pub fingerprint: u64,
    pub watched_button: bool,
    pub hover_glow: bool,
    pub quick_select: bool,
    pub has_download_suggestions: bool,
    pub has_resource_search: bool,
    pub has_agent_tools: bool,
    pub has_resolve_url: bool,
    pub has_settings_ui: bool,
}

fn scan_static_hints(pack: &Pack, dir: &std::path::Path) -> StaticHints {
    if pack.main.is_empty() {
        return StaticHints::default();
    }
    let Ok(bytes) = std::fs::read(dir.join(&pack.main)) else {
        return StaticHints::default();
    };
    let fingerprint = fnv1a64(&bytes);
    let text = String::from_utf8_lossy(&bytes);
    let watched_button = pack.has("library.write")
        && text.contains("episodeWatchedButton")
        && !text.contains("episodeWatchedButton(false)");
    let hover_glow = text.contains("hoverGlow") && !text.contains("hoverGlow(false)");
    let quick_select = pack.has("library.read")
        && text.contains("downloadQuickSelect")
        && !text.contains("downloadQuickSelect(false)");
    let has_download_suggestions = text.contains("pluginDownloadSuggestions");
    let has_resource_search =
        text.contains("resourceSearch") || text.contains("pluginSearchResources");
    let has_agent_tools = text.contains("agentTools") || text.contains("pluginInvokeTool");
    let has_resolve_url = pack.has("url.resolve") || text.contains("pluginResolveUrl");
    let has_settings_ui = text.contains("pluginUIEntries")
        && (!text.contains("playerMenu")
            || text.contains("textSetting")
            || text.contains("selectSetting")
            || text.contains("settings."));
    StaticHints {
        fingerprint,
        watched_button,
        hover_glow,
        quick_select,
        has_download_suggestions,
        has_resource_search,
        has_agent_tools,
        has_resolve_url,
        has_settings_ui,
    }
}

/// Persisted lightweight metadata snapshot for one JS plugin.
#[derive(Debug, Default, Clone, PartialEq)]
struct CachedPluginMeta {
    version: String,
    fingerprint: u64,
    entries: Vec<Value>,
    block_words: Vec<String>,
    extensions: Extensions,
}

impl CachedPluginMeta {
    fn to_value(&self) -> Value {
        let colors: Vec<Value> = self
            .extensions
            .colors
            .iter()
            .map(|(name, color)| json!({ "name": name, "color": color }))
            .collect();
        let resource_search = self.extensions.resource_search.as_ref().map(|p| {
            let sources: Vec<Value> = p
                .sources
                .iter()
                .map(|s| json!({ "id": s.id, "name": s.name }))
                .collect();
            json!({ "title": p.title, "sources": sources })
        });
        let agent_tools: Vec<Value> = self
            .extensions
            .agent_tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.parameters,
                })
            })
            .collect();
        let danmaku_engines: Vec<Value> = self
            .extensions
            .danmaku_engines
            .iter()
            .map(|e| json!({ "id": e.id, "name": e.name }))
            .collect();
        json!({
            "version": self.version,
            "fingerprint": self.fingerprint.to_string(),
            "entries": self.entries,
            "block_words": self.block_words,
            "extensions": {
                "speeds": self.extensions.speeds,
                "colors": colors,
                "hex_input": self.extensions.hex_input,
                "watched_button": self.extensions.watched_button,
                "hover_glow": self.extensions.hover_glow,
                "quick_select": self.extensions.quick_select,
                "opening": self.extensions.opening,
                "strip": self.extensions.strip.as_ref().map(|c| overlays::color_name(c.clone())),
                "density": self.extensions.density.as_ref().map(|c| overlays::color_name(c.clone())),
                "resource_search": resource_search,
                "agent_tools": agent_tools,
                "danmaku_engines": danmaku_engines,
            }
        })
    }

    fn from_value(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let version = obj.get("version")?.as_str()?.to_string();
        let fingerprint = obj
            .get("fingerprint")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| v.as_u64())
            })
            .unwrap_or(0);
        let entries = obj
            .get("entries")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let block_words = strings(obj.get("block_words")).unwrap_or_default();
        let mut extensions = Extensions::default();
        if let Some(ext) = obj.get("extensions").and_then(Value::as_object) {
            extensions.speeds = ext
                .get("speeds")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            extensions.colors = ext
                .get("colors")
                .and_then(Value::as_array)
                .map(|l| {
                    l.iter()
                        .filter_map(|c| {
                            let color = text_of(c, "color");
                            (!color.is_empty()).then(|| (text_of(c, "name"), color))
                        })
                        .collect()
                })
                .unwrap_or_default();
            extensions.hex_input = ext
                .get("hex_input")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            extensions.watched_button = ext
                .get("watched_button")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            extensions.hover_glow = ext
                .get("hover_glow")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            extensions.quick_select = ext
                .get("quick_select")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            extensions.opening = ext.get("opening").and_then(Value::as_f64).unwrap_or(0.0);
            extensions.strip = ext
                .get("strip")
                .and_then(Value::as_str)
                .and_then(overlays::color_named);
            extensions.density = ext
                .get("density")
                .and_then(Value::as_str)
                .and_then(overlays::color_named);
            extensions.resource_search =
                ext.get("resource_search")
                    .and_then(Value::as_object)
                    .map(|p| {
                        let title = p
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let sources = p
                            .get("sources")
                            .and_then(Value::as_array)
                            .map(|list| {
                                list.iter()
                                    .filter_map(|s| {
                                        let id = text_of(s, "id");
                                        (!id.is_empty()).then(|| ResourceSearchSource {
                                            name: text_of(s, "name"),
                                            id,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        extensions::ResourceSearchProvider { title, sources }
                    });
            extensions.agent_tools = ext
                .get("agent_tools")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|t| {
                            let name = text_of(t, "name");
                            (!name.is_empty()).then(|| extensions::PluginAgentTool {
                                name,
                                description: text_of(t, "description"),
                                parameters: t.get("parameters").cloned().unwrap_or_else(
                                    || json!({ "type": "object", "properties": {} }),
                                ),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            extensions.danmaku_engines = ext
                .get("danmaku_engines")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(|e| {
                            let id = text_of(e, "id");
                            let name = text_of(e, "name");
                            (!id.is_empty() && !name.is_empty())
                                .then(|| DanmakuEngineEntry { id, name })
                        })
                        .collect()
                })
                .unwrap_or_default();
        }
        Some(CachedPluginMeta {
            version,
            fingerprint,
            entries,
            block_words,
            extensions,
        })
    }
}

fn load_plugin_cache(db: &erika_store::Db) -> BTreeMap<String, CachedPluginMeta> {
    let Some(text) = db.extension(CACHE_EXTENSION) else {
        return BTreeMap::new();
    };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (id, value) in map {
        if let Some(meta) = CachedPluginMeta::from_value(&value) {
            out.insert(id, meta);
        }
    }
    out
}

fn save_plugin_cache(db: &erika_store::Db, cache: &BTreeMap<String, CachedPluginMeta>) {
    if cache.is_empty() {
        db.set_extension(CACHE_EXTENSION, None);
        return;
    }
    let mut map = Map::new();
    for (id, meta) in cache {
        map.insert(id.clone(), meta.to_value());
    }
    db.set_extension(CACHE_EXTENSION, Some(&Value::Object(map).to_string()));
}

/// How much of a video's opening `extend.openingProfile` measures when the
/// plugin does not say.
const OPENING_SECONDS: f64 = 10.0;

/// How long a cached `library.getShows()` snapshot stays valid without an
/// explicit library/catalog invalidation event.
const LIBRARY_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(30);

struct LibraryCache {
    value: Value,
    cached_at: web_time::Instant,
    version: u64,
}

/// One JavaScript danmaku layout engine registered via `extend.danmakuEngine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DanmakuEngineEntry {
    pub id: String,
    pub name: String,
}

/// What a running plugin added to Erika's controls (`extend`).
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Extensions {
    pub speeds: Vec<f64>,
    /// Names and `#RRGGBB` colors for sending danmaku.
    pub colors: Vec<(String, String)>,
    pub hex_input: bool,
    pub watched_button: bool,
    pub hover_glow: bool,
    pub quick_select: bool,
    /// How many seconds of each video's opening to measure, 0 when no
    /// plugin asked.
    pub opening: f64,
    /// The progress line along the bottom of the picture, and its color.
    pub strip: Option<PluginColor>,
    /// The danmaku density chart along the bottom, and its color.
    pub density: Option<PluginColor>,
    /// Resource search provider for the downloader modal (`extend.resourceSearch`).
    pub resource_search: Option<extensions::ResourceSearchProvider>,
    /// AI assistant tools registered by this plugin (`extend.agentTools`).
    pub agent_tools: Vec<extensions::PluginAgentTool>,
    /// JavaScript danmaku engines registered by this plugin (`extend.danmakuEngine`).
    pub danmaku_engines: Vec<DanmakuEngineEntry>,
    /// Player HUD layout override (`extend.playerLayout`).
    pub hud_layout: Option<PlayerHudLayout>,
    /// Whether this plugin enables dragging the player window from anywhere (`extend.windowDrag`).
    pub window_drag: bool,
}

/// One upscaler model or post-process filter declared by an enabled plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PluginShaderItem {
    pub full_id: String,
    pub plugin_id: String,
    pub group_id: String,
    pub group_name: String,
    pub name: String,
}

/// An installed plugin.
struct Installed {
    pack: Pack,
    dir: PathBuf,
    /// Content-addressed local icon URL, refreshed on load and update so
    /// native image caches never hold onto a replaced icon.
    image: Option<MediaSource>,
    /// Static capability hints scanned without starting Boa.
    hints: StaticHints,
    /// `pluginUIEntries` and `pluginBlockWords` as the script left them.
    entries: Vec<Value>,
    block_words: Vec<String>,
    loaded: bool,
    error: String,
}

impl Installed {
    /// Plugins with host-level background capabilities that must run before any
    /// playback, download, search, or settings interaction.
    fn is_eager_host(&self, has_valid_cache: bool) -> bool {
        if self.pack.main.is_empty() {
            return false;
        }
        self.pack.has("system.override")
            || self.pack.has("library.sources")
            || self.pack.has("agent.peers")
            || self.pack.has("cli")
            || (!has_valid_cache
                && (self.hints.has_resource_search
                    || self.hints.has_agent_tools
                    || self.pack.has("danmaku.renderer")))
    }

    /// Plugins that extend playback, danmaku, or player overlays and can stay
    /// dormant until a video starts playing.
    pub(super) fn is_playback_plugin(&self) -> bool {
        !self.pack.main.is_empty()
            && (self.pack.has("danmaku.modify")
                || self.pack.has("danmaku.renderer")
                || self.pack.has("player.control")
                || self.pack.has("player.overlay")
                || self.pack.has("player.layout")
                || self.pack.has("player.window_drag")
                || matches!(self.pack.category, PluginCategory::Danmaku))
    }

    /// Playback-only plugins whose Boa JS context can be safely recycled when
    /// the player closes and re-created lazily on the next video.
    fn is_playback_only(&self) -> bool {
        self.is_playback_plugin()
            && !self.pack.has("system.override")
            && !self.pack.has("library.sources")
            && !self.pack.has("agent.peers")
            && !self.pack.has("cli")
            && !self.pack.has("url.resolve")
            && !self.hints.has_download_suggestions
            && !self.hints.has_resource_search
            && !self.hints.has_agent_tools
    }

    pub(super) fn wants_download_suggestions(&self) -> bool {
        !self.pack.main.is_empty()
            && (self.hints.has_download_suggestions
                || (self.pack.has("library.read") && self.hints.quick_select))
    }
}

fn installed_icon(pack: &Pack, dir: &std::path::Path) -> Option<MediaSource> {
    pack.image
        .as_deref()
        .and_then(|name| store::cached_local_file(&dir.join(name)))
        .map(MediaSource::new)
}

fn start_runtime_blocking(
    pack: &Pack,
    dir: &std::path::Path,
    snapshot: &Value,
) -> Result<Runtime, String> {
    let script = std::fs::read_to_string(dir.join(&pack.main))
        .map_err(|error| format!("读不到 {}：{error}", pack.main))?;
    Runtime::start(pack, &script, snapshot)
}

/// Work done on other threads.
enum Done {
    Scanned(Vec<(Pack, PathBuf, Option<MediaSource>, StaticHints)>),
    RuntimeStarted(String, Result<Runtime, String>),
    Market(Vec<store::Listing>, Vec<String>),
    Installed(String, Result<Pack, String>),
    Fetched(String, u64, u64, Result<Value, String>),
    ExternalLoaded(String, u64, u64, String, Result<String, String>),
    ResolveTimeout(u64),
    /// The first seconds of the video at the address, measured.
    #[cfg(liberika_kernel)]
    Opening(u64, Result<Value, String>),
    /// A request of a link's resolution answered.
    Resolved(u64, Result<Value, String>),
    /// Sidecar danmaku downloaded for a resolved `play` response (`danmakuUrl`).
    ResolvedDanmaku {
        revision: u64,
        name: String,
        result: Result<String, String>,
    },
    SourceMetadata(
        sources::metadata::Work,
        erika_catalog::resolve::FileResolution,
    ),
    #[cfg(feature = "bern-module-anime")]
    EpisodeWatched(
        u64,
        erika_dandanplay::Result<erika_dandanplay::catalog::Details>,
    ),
    /// A plugin's parsed README, with public market pictures localized.
    Readme(String, Result<Vec<DocBlock>, String>),
    /// An in-flight plugin resource search timed out.
    ResourceSearchTimeout(u64),
}

/// Capture the engine wake target before starting async work. A discarded engine
/// must not be retained by a socket or a timer.
fn completion<T: Send + 'static>(
    inbox: &Arc<Mutex<Vec<Done>>>,
    wrap: impl FnOnce(T) -> Done + Send + 'static,
) -> impl FnOnce(T) + Send + 'static {
    let inbox = Arc::downgrade(inbox);
    let wake = bern::wake::waker();
    move |answer| {
        if let Some(inbox) = inbox.upgrade() {
            inbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(wrap(answer));
            if let Some(wake) = wake {
                wake.wake();
            }
        }
    }
}

pub(crate) struct Plugins {
    installed: Vec<Installed>,
    listings: Vec<store::Listing>,
    pub(crate) saved: Saved,
    runtimes: HashMap<String, Runtime>,
    inbox: Arc<Mutex<Vec<Done>>>,
    loading: bool,
    error: String,
    busy: Vec<String>,
    pub(crate) started: bool,
    /// True while the initial installed-plugin directory scan runs off-thread.
    pub(crate) scanning: bool,
    /// True once the plugin market has been requested (on Plugins page visit or refresh).
    market_loaded: bool,
    /// Enabled plugins whose context could not start yet, as before the
    /// system's JavaScript host runs.
    waiting: Vec<String>,
    /// Plugin IDs currently initializing their JS runtime on the startup worker.
    starting_runtimes: HashSet<String>,
    /// Number of plugin runtime initializations currently in flight on the worker.
    starting_in_flight: usize,
    /// Persisted metadata cache for lazy-started plugins (`plugins.cache.v1`).
    cache: BTreeMap<String, CachedPluginMeta>,
    /// Settings actions clicked while a dormant plugin's JS runtime is booting.
    pending_actions: Vec<(String, String)>,
    /// Download folder suggestion query waiting for dormant plugins to boot.
    pending_suggest: Option<(u64, String, HashSet<String>)>,
    /// `match_revision` for which `profile_opening()` was already triggered.
    opening_profiled_revision: u64,
    /// What `danmaku.addFilter` added.
    filters: Vec<String>,
    /// What handlers' promises answer, by their tags.
    later: HashMap<u64, Purpose>,
    /// What each running plugin added to the controls.
    extensions: HashMap<String, Extensions>,
    next_tag: u64,
    /// The download whose folders the plugins are asked for.
    suggesting: u64,
    /// In-flight resource search across registered plugins.
    active_resource_search: Option<extensions::ActiveResourceSearch>,
    /// Pending AI tool invocations (`erika.call_plugin_tool`).
    tool_calls: HashMap<u64, extensions::PendingToolCall>,
    /// The link a plugin is resolving.
    resolution: Option<links::Resolution>,
    /// In-flight sidecar danmaku download triggered by `url.resolve`'s `danmakuUrl`.
    pending_danmaku_fetch: Option<http::Pending>,
    source_metadata: sources::metadata::Queue,
    #[cfg(feature = "bern-module-anime")]
    watches: watched::Pending,
    /// The comments of what plays, by track, and the track passing along
    /// the plugins.
    tracks: BTreeMap<String, hooks::Track>,
    last_track: String,
    chain: Option<hooks::Chain>,
    waiting_tracks: Vec<String>,
    /// In-flight JavaScript danmaku engine layout passes (`pluginRenderDanmaku`).
    danmaku_renders: HashMap<u64, hooks::PendingDanmakuRender>,
    /// Whether the anime module shows the episodes' mark buttons.
    watched_button: bool,
    hover_glow: bool,
    /// Cached `library.getShows()` snapshot so playback hot paths (`play`,
    /// `pause`, `seek`) never rescan SQLite on every event.
    library_version: u64,
    library_cache: Mutex<Option<LibraryCache>>,
    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    processes: HashMap<String, std::process::Child>,
}

impl Default for Plugins {
    fn default() -> Self {
        Plugins {
            installed: Vec::new(),
            listings: Vec::new(),
            saved: Saved::default(),
            runtimes: HashMap::new(),
            inbox: Arc::default(),
            loading: false,
            error: String::new(),
            busy: Vec::new(),
            started: false,
            scanning: false,
            market_loaded: false,
            waiting: Vec::new(),
            starting_runtimes: HashSet::new(),
            starting_in_flight: 0,
            cache: BTreeMap::new(),
            pending_actions: Vec::new(),
            pending_suggest: None,
            opening_profiled_revision: 0,
            filters: Vec::new(),
            later: HashMap::new(),
            extensions: HashMap::new(),
            next_tag: 1,
            suggesting: 0,
            active_resource_search: None,
            tool_calls: HashMap::new(),
            resolution: None,
            pending_danmaku_fetch: None,
            source_metadata: sources::metadata::Queue::default(),
            #[cfg(feature = "bern-module-anime")]
            watches: watched::Pending::default(),
            tracks: BTreeMap::new(),
            last_track: String::new(),
            chain: None,
            waiting_tracks: Vec::new(),
            danmaku_renders: HashMap::new(),
            watched_button: false,
            hover_glow: false,
            library_version: 0,
            library_cache: Mutex::new(None),
            #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
            processes: HashMap::new(),
        }
    }
}

impl Plugins {
    fn find(&self, id: &str) -> Option<&Installed> {
        self.installed.iter().find(|plugin| plugin.pack.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Installed> {
        self.installed
            .iter_mut()
            .find(|plugin| plugin.pack.id == id)
    }

    /// The plugins whose contexts run.
    fn running(&self) -> Vec<String> {
        self.runtimes.keys().cloned().collect()
    }

    fn invoke(
        &mut self,
        id: &str,
        name: &str,
        arg: Option<&Value>,
        snapshot: &Value,
        tag: u64,
        purpose: Purpose,
    ) {
        if let Some(runtime) = self.runtimes.get_mut(id) {
            if tag != 0 {
                self.later.insert(tag, purpose.clone());
            }
            runtime.invoke(name, arg, snapshot, tag, purpose);
        }
    }

    fn enabled(&self, id: &str) -> bool {
        self.saved.enabled.iter().any(|enabled| enabled == id)
    }

    pub(super) fn is_enabled_active(&self, id: &str) -> bool {
        self.enabled(id)
            && self
                .find(id)
                .is_some_and(|plugin| plugin.pack.unsupported().is_empty())
    }

    /// Whether every direct and transitive prerequisite declared in `pluginDepends`
    /// is installed, enabled, and supported.
    pub(super) fn all_depends_enabled_active(&self, pack: &Pack) -> bool {
        fn check(plugins: &Plugins, deps: &[String], visiting: &mut HashSet<String>) -> bool {
            for dep in deps {
                if !plugins.is_enabled_active(dep) {
                    return false;
                }
                if !visiting.insert(dep.clone()) {
                    continue;
                }
                if let Some(plugin) = plugins.find(dep)
                    && !check(plugins, &plugin.pack.plugin_depends, visiting)
                {
                    return false;
                }
            }
            true
        }
        let mut visiting = HashSet::new();
        visiting.insert(pack.id.clone());
        check(self, &pack.plugin_depends, &mut visiting)
    }

    pub(super) fn plugin_display_name(&self, id: &str) -> String {
        if let Some(plugin) = self.find(id) {
            return plugin.pack.name.clone();
        }
        if let Some(listing) = self.listings.iter().find(|listing| listing.pack.id == id) {
            return listing.pack.name.clone();
        }
        id.to_string()
    }

    pub(super) fn installed_id_set(&self) -> HashSet<String> {
        self.installed
            .iter()
            .map(|plugin| plugin.pack.id.clone())
            .collect()
    }

    pub(super) fn known_plugin_names(&self) -> HashMap<String, String> {
        let mut names = HashMap::new();
        for listing in &self.listings {
            names.insert(listing.pack.id.clone(), listing.pack.name.clone());
        }
        for plugin in &self.installed {
            names.insert(plugin.pack.id.clone(), plugin.pack.name.clone());
        }
        names
    }

    pub(super) fn missing_installed_depends(&self, depends: &[String]) -> Vec<String> {
        depends
            .iter()
            .filter(|dep| self.find(dep).is_none())
            .cloned()
            .collect()
    }

    pub(super) fn disabled_installed_depends(&self, depends: &[String]) -> Vec<String> {
        depends
            .iter()
            .filter(|dep| self.find(dep).is_some() && !self.is_enabled_active(dep))
            .cloned()
            .collect()
    }

    fn format_depend_labels(&self, ids: &[String]) -> String {
        let names = self.known_plugin_names();
        ids.iter()
            .map(|dep_id| match names.get(dep_id) {
                Some(name) if !name.is_empty() && name != dep_id => {
                    format!("「{name}」（{dep_id}）")
                }
                _ => format!("「{dep_id}」"),
            })
            .collect::<Vec<_>>()
            .join("、")
    }

    /// Return all enabled plugins that directly or transitively depend on `target_id`,
    /// ordered dependents-first (reverse topological order) for clean teardown.
    fn enabled_dependents_of(&self, target_id: &str) -> Vec<String> {
        let mut affected = HashSet::new();
        let mut frontier = vec![target_id.to_string()];
        while let Some(current) = frontier.pop() {
            for plugin in &self.installed {
                let id = &plugin.pack.id;
                if id == target_id || !self.enabled(id) || affected.contains(id) {
                    continue;
                }
                if plugin.pack.plugin_depends.iter().any(|dep| dep == &current) {
                    affected.insert(id.clone());
                    frontier.push(id.clone());
                }
            }
        }
        let ids: Vec<String> = affected.into_iter().collect();
        let mut ordered = self.topo_sort_ids(&ids);
        ordered.reverse();
        ordered
    }

    /// Order `ids` so every prerequisite in `pluginDepends` comes before plugins
    /// that depend on it; ties follow `(priority, id)`.
    pub(super) fn topo_sort_ids(&self, ids: &[String]) -> Vec<String> {
        let mut unique: Vec<String> = Vec::with_capacity(ids.len());
        let mut set: HashSet<String> = HashSet::with_capacity(ids.len());
        for id in ids {
            if set.insert(id.clone()) {
                unique.push(id.clone());
            }
        }
        let order_key = |id: &str| -> (i64, String) {
            self.find(id)
                .map(|plugin| (plugin.pack.priority, plugin.pack.id.clone()))
                .unwrap_or((i64::MAX, id.to_string()))
        };
        let mut indegree: HashMap<String, usize> =
            unique.iter().map(|id| (id.clone(), 0usize)).collect();
        let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
        for id in &unique {
            if let Some(plugin) = self.find(id) {
                for dep in &plugin.pack.plugin_depends {
                    if set.contains(dep) && dep != id {
                        *indegree.entry(id.clone()).or_default() += 1;
                        dependents.entry(dep.clone()).or_default().push(id.clone());
                    }
                }
            }
        }
        let mut ready: Vec<String> = indegree
            .iter()
            .filter_map(|(id, &deg)| (deg == 0).then(|| id.clone()))
            .collect();
        ready.sort_by_key(|id| order_key(id));

        let mut out = Vec::with_capacity(unique.len());
        while !ready.is_empty() {
            let current = ready.remove(0);
            out.push(current.clone());
            if let Some(children) = dependents.get(&current) {
                let mut added = false;
                for child in children {
                    if let Some(deg) = indegree.get_mut(child) {
                        *deg = deg.saturating_sub(1);
                        if *deg == 0 {
                            ready.push(child.clone());
                            added = true;
                        }
                    }
                }
                if added {
                    ready.sort_by_key(|id| order_key(id));
                }
            }
        }
        if out.len() < unique.len() {
            let mut rest: Vec<String> = unique.into_iter().filter(|id| !out.contains(id)).collect();
            rest.sort_by_key(|id| order_key(id));
            out.extend(rest);
        }
        out
    }

    /// Resolve the active player HUD layout from enabled `player.layout` plugins
    /// by priority (smaller priority wins). Falls back to `Default` if the
    /// plugin's prerequisites (such as `erika.progress_strip`) are not enabled.
    pub(crate) fn active_hud_layout(&self, plugins_feature_enabled: bool) -> PlayerHudLayout {
        if !plugins_feature_enabled {
            return PlayerHudLayout::Default;
        }
        for plugin in &self.installed {
            let id = plugin.pack.id.as_str();
            if !self.is_enabled_active(id)
                || !plugin.pack.has("player.layout")
                || !self.all_depends_enabled_active(&plugin.pack)
            {
                continue;
            }
            if let Some(layout) = self
                .extensions
                .get(id)
                .and_then(|ext| ext.hud_layout.clone())
            {
                return layout;
            }
        }
        PlayerHudLayout::Default
    }

    /// Whether any enabled `player.window_drag` plugin with satisfied
    /// prerequisites currently turns on dragging the window from the video area.
    pub(crate) fn active_window_drag(&self, plugins_feature_enabled: bool) -> bool {
        if !plugins_feature_enabled {
            return false;
        }
        self.installed.iter().any(|plugin| {
            let id = plugin.pack.id.as_str();
            self.is_enabled_active(id)
                && plugin.pack.has("player.window_drag")
                && self.all_depends_enabled_active(&plugin.pack)
                && self.extensions.get(id).is_some_and(|ext| ext.window_drag)
        })
    }

    /// The block-list entries of every enabled plugin (live or cached), and
    /// what plugins added since.
    pub(crate) fn block_words(&self) -> Vec<String> {
        self.installed
            .iter()
            .filter(|plugin| {
                self.enabled(&plugin.pack.id) && (plugin.loaded || !plugin.block_words.is_empty())
            })
            .flat_map(|plugin| plugin.block_words.iter().cloned())
            .chain(self.filters.iter().cloned())
            .collect()
    }

    /// Whether any running plugin currently requests a bottom progress strip.
    pub(crate) fn has_progress_strip(&self) -> bool {
        self.extensions.values().any(|ext| ext.strip.is_some())
    }

    /// Whether any running plugin currently requests a danmaku density chart.
    pub(crate) fn has_danmaku_density(&self) -> bool {
        self.extensions.values().any(|ext| ext.density.is_some())
    }

    /// What the running plugins added to the controls, together, merged in
    /// deterministic plugin priority order.
    pub(crate) fn extensions(&self) -> Extensions {
        let mut all = Extensions::default();
        let mut visited = HashSet::new();
        let merge = |all: &mut Extensions, extension: &Extensions| {
            all.speeds.extend(&extension.speeds);
            for color in &extension.colors {
                if !all.colors.contains(color) {
                    all.colors.push(color.clone());
                }
            }
            all.hex_input |= extension.hex_input;
            all.watched_button |= extension.watched_button;
            all.hover_glow |= extension.hover_glow;
            all.quick_select |= extension.quick_select;
            all.opening = all.opening.max(extension.opening);
            all.strip = all.strip.clone().or_else(|| extension.strip.clone());
            all.density = all.density.clone().or_else(|| extension.density.clone());
            all.hud_layout = all
                .hud_layout
                .clone()
                .or_else(|| extension.hud_layout.clone());
            all.window_drag |= extension.window_drag;
        };
        for plugin in &self.installed {
            if let Some(extension) = self.extensions.get(&plugin.pack.id) {
                visited.insert(plugin.pack.id.as_str());
                merge(&mut all, extension);
            }
        }
        let mut extra_keys: Vec<&str> = self
            .extensions
            .keys()
            .map(String::as_str)
            .filter(|id| !visited.contains(id))
            .collect();
        extra_keys.sort_unstable();
        for id in extra_keys {
            if let Some(extension) = self.extensions.get(id) {
                merge(&mut all, extension);
            }
        }
        all
    }

    #[cfg(test)]
    pub(crate) fn insert_test_speeds(&mut self, plugin_id: &str, speeds: Vec<f64>) {
        let mut ext = Extensions::default();
        ext.speeds = speeds;
        self.extensions.insert(plugin_id.into(), ext);
    }
}

/// The settings sheet with no plugin open.
/// No plugin's page open.
pub(crate) fn closed_info() -> PluginInfo {
    PluginInfo {
        open: false,
        plugin: None,
        loading: false,
        error: String::new(),
        blocks: Vec::new(),
    }
}

/// Where a plugin's `README.md` and `media/` assets live: in its folder once
/// installed, beside what the market lists, or in the package this build carries.
struct PluginDocSource {
    id: String,
    installed_dir: Option<PathBuf>,
    listing_files: Option<store::Files>,
    media: Vec<pack::PackMedia>,
}

const EPK_BASE_PREFIX: &str = "epk://local/";

fn looks_like_url(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
        || trimmed.starts_with(EPK_BASE_PREFIX)
        || trimmed.starts_with('/')
}

fn normalized_media_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("./")
        .trim_start_matches(EPK_BASE_PREFIX)
        .replace('\\', "/")
}

fn relative_suffix_for(
    url: &str,
    base_dir_url: Option<&str>,
    folder_url: Option<&str>,
) -> Option<String> {
    if let Some(rel) = url.strip_prefix(EPK_BASE_PREFIX) {
        return Some(normalized_media_key(rel));
    }
    if let Some(dir_url) = base_dir_url
        && let Some(rest) = url.strip_prefix(dir_url)
    {
        return Some(normalized_media_key(rest.trim_start_matches('/')));
    }
    if let Some(folder) = folder_url
        && let Some(rest) = url.strip_prefix(folder)
    {
        return Some(normalized_media_key(rest.trim_start_matches('/')));
    }
    None
}

impl PluginDocSource {
    fn of(
        id: &str,
        installed: Option<&Installed>,
        listing: Option<&store::Listing>,
    ) -> Option<PluginDocSource> {
        let installed_dir = installed.map(|plugin| plugin.dir.clone());
        let listing_files = listing.map(|l| l.files.clone());
        let media = installed
            .map(|plugin| plugin.pack.media.clone())
            .filter(|list| !list.is_empty())
            .or_else(|| {
                listing
                    .map(|l| {
                        if !l.media.is_empty() {
                            l.media.clone()
                        } else {
                            l.pack.media.clone()
                        }
                    })
                    .filter(|list| !list.is_empty())
            })
            .unwrap_or_default();
        let has_installed_readme = installed_dir
            .as_ref()
            .is_some_and(|dir| dir.join("README.md").is_file());
        if !has_installed_readme && listing_files.is_none() && media.is_empty() {
            return None;
        }
        Some(PluginDocSource {
            id: id.to_string(),
            installed_dir,
            listing_files,
            media,
        })
    }

    fn read_readme(&self) -> Option<(String, String)> {
        if let Some(path) = self
            .installed_dir
            .as_ref()
            .map(|dir| dir.join("README.md"))
            .filter(|path| path.is_file())
            && let Ok(bytes) = std::fs::read(&path)
        {
            let base = MediaSource::file(path).url;
            return Some((String::from_utf8_lossy(&bytes).into_owned(), base));
        }
        match self.listing_files.as_ref()? {
            store::Files::Local(package) => {
                let bytes = store::package_file(package, "README.md").ok()?;
                Some((
                    String::from_utf8_lossy(&bytes).into_owned(),
                    format!("{EPK_BASE_PREFIX}README.md"),
                ))
            }
            store::Files::Folder(address) => {
                let url = format!("{address}/README.md");
                let bytes = store::readme(&url).ok()?;
                Some((String::from_utf8_lossy(&bytes).into_owned(), url))
            }
        }
    }

    fn resolve_relative_asset(&self, relative: &str) -> Option<String> {
        let rel = normalized_media_key(relative);
        if rel.is_empty() {
            return None;
        }
        if let Some(dir) = &self.installed_dir {
            let local = dir.join(&rel);
            if let Some(cached) = store::cached_local_file(&local) {
                return Some(cached);
            }
        }
        match self.listing_files.as_ref()? {
            store::Files::Local(package) => store::cache_package_asset(&self.id, package, &rel),
            store::Files::Folder(folder) => {
                let remote = format!("{folder}/{rel}");
                Some(store::cached_image(&remote).unwrap_or(remote))
            }
        }
    }

    fn resolve_url(&self, url: &str) -> Option<String> {
        if let Some(rel) = url.strip_prefix(EPK_BASE_PREFIX) {
            return self.resolve_relative_asset(rel);
        }
        if url.starts_with("file://") {
            if let Some(path) = bern::files::file_path(url).filter(|p| p.is_file()) {
                return store::cached_local_file(&path).or_else(|| Some(url.to_string()));
            }
            if let Some(dir) = &self.installed_dir {
                let dir_url = MediaSource::file(dir.clone()).url;
                if let Some(rel) = relative_suffix_for(url, Some(&dir_url), None)
                    && let Some(found) = self.resolve_relative_asset(&rel)
                {
                    return Some(found);
                }
            }
            return None;
        }
        if url.starts_with("https://") || url.starts_with("http://") {
            return Some(store::cached_image(url).unwrap_or_else(|| url.to_string()));
        }
        self.resolve_relative_asset(url)
    }

    /// Parse README and merge `pack.media` gallery items on the worker thread.
    fn blocks(self) -> Result<Vec<DocBlock>, String> {
        let mut blocks = match self.read_readme() {
            Some((text, base)) => markdown::blocks(&text, &base),
            None => Vec::new(),
        };
        let installed_dir_url = self
            .installed_dir
            .as_ref()
            .map(|dir| MediaSource::file(dir.clone()).url);
        let folder_url = match self.listing_files.as_ref() {
            Some(store::Files::Folder(folder)) => Some(folder.as_str()),
            _ => None,
        };
        let mut seen = std::collections::HashSet::new();
        for block in &mut blocks {
            if !matches!(block.kind, DocKind::Image) {
                continue;
            }
            let Some(image) = &mut block.image else {
                continue;
            };
            let raw_url = image.url.clone();
            seen.insert(raw_url.clone());
            let rel_suffix =
                relative_suffix_for(&raw_url, installed_dir_url.as_deref(), folder_url);
            if let Some(rel) = &rel_suffix {
                seen.insert(rel.clone());
            }
            let resolved = self
                .resolve_url(&raw_url)
                .unwrap_or_else(|| raw_url.clone());
            seen.insert(resolved.clone());
            *image = MediaSource::new(resolved);
            if block.text == raw_url || looks_like_url(&block.text) {
                let matched_caption = self
                    .media
                    .iter()
                    .find(|item| {
                        let key = normalized_media_key(&item.src);
                        item.src == raw_url || rel_suffix.as_deref() == Some(key.as_str())
                    })
                    .map(|item| item.caption.trim().to_string())
                    .filter(|caption| !caption.is_empty());
                block.text = matched_caption.unwrap_or_default();
            }
        }
        let mut gallery = Vec::new();
        for item in &self.media {
            let key = normalized_media_key(&item.src);
            if seen.contains(&item.src) || seen.contains(&key) {
                continue;
            }
            let Some(resolved) = self.resolve_url(&item.src) else {
                continue;
            };
            if seen.contains(&resolved) {
                continue;
            }
            seen.insert(item.src.clone());
            seen.insert(key);
            seen.insert(resolved.clone());
            gallery.push(DocBlock {
                id: 0,
                kind: DocKind::Image,
                text: item.caption.trim().to_string(),
                detail: String::new(),
                marker: String::new(),
                depth: 0,
                image: Some(MediaSource::new(resolved)),
            });
        }
        if !gallery.is_empty() {
            let insert_at = usize::from(
                blocks
                    .first()
                    .is_some_and(|block| matches!(block.kind, DocKind::Title)),
            );
            blocks.splice(insert_at..insert_at, gallery);
        }
        for (index, block) in blocks.iter_mut().enumerate() {
            block.id = index as i64;
        }
        Ok(blocks)
    }
}

#[cfg(test)]
fn cache_readme_images(blocks: &mut [DocBlock], mut cache: impl FnMut(&str) -> Option<String>) {
    for block in blocks {
        if let Some(image) = &mut block.image {
            if let Some(local) = cache(&image.url) {
                *image = MediaSource::new(local);
            }
        }
    }
}

#[cfg(test)]
mod market_readme_tests {
    use super::*;

    #[test]
    fn readme_pictures_are_cached_after_resolving_the_original_base() {
        let base = "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/tools/README.md";
        let mut blocks = markdown::blocks(
            "# Tools\n\n![icon](icon.png)\n\n![other](https://example.com/a.png)",
            base,
        );
        let original =
            "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/tools/icon.png";
        let mut seen = Vec::new();
        cache_readme_images(&mut blocks, |url| {
            seen.push(url.to_string());
            (url == original).then(|| "file:///cache/icon.png".to_string())
        });
        assert!(seen.iter().any(|url| url == original));
        let images: Vec<_> = blocks
            .iter()
            .filter_map(|block| block.image.as_ref().map(|image| image.url.as_str()))
            .collect();
        assert_eq!(
            images,
            vec!["file:///cache/icon.png", "https://example.com/a.png"]
        );
    }

    #[test]
    fn pack_media_extracts_epk_gifs_and_deduplicates_readme_images() {
        use std::io::Write;
        let gif: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let opt = zip::write::SimpleFileOptions::default();
            zip.start_file("README.md", opt).unwrap();
            zip.write_all(b"# Demo Plugin\n\nIntro text.\n\n![first](media/hero.gif)\n")
                .unwrap();
            zip.start_file("media/hero.gif", opt).unwrap();
            zip.write_all(gif).unwrap();
            zip.start_file("media/extra.gif", opt).unwrap();
            zip.write_all(gif).unwrap();
            zip.finish().unwrap();
        }
        let leaked: &'static [u8] = Box::leak(cursor.into_inner().into_boxed_slice());
        let doc = PluginDocSource {
            id: format!("test.media.{}", std::process::id()),
            installed_dir: None,
            listing_files: Some(store::Files::Local(leaked)),
            media: vec![
                pack::PackMedia {
                    src: "media/hero.gif".into(),
                    kind: "gif".into(),
                    caption: "主展示".into(),
                },
                pack::PackMedia {
                    src: "media/extra.gif".into(),
                    kind: "gif".into(),
                    caption: "补充动图".into(),
                },
            ],
        };
        let blocks = doc.blocks().unwrap();
        // Block 0 is Title, Block 1 is the non-duplicate extra.gif inserted at top,
        // and hero.gif in README is NOT duplicated and receives its caption.
        assert!(matches!(blocks[0].kind, DocKind::Title));
        assert!(matches!(blocks[1].kind, DocKind::Image));
        assert_eq!(blocks[1].text, "补充动图");
        assert!(blocks[1].image.as_ref().unwrap().url.starts_with("file://"));
        assert!(blocks[1].image.as_ref().unwrap().url.ends_with("extra.gif"));

        let image_blocks: Vec<&DocBlock> = blocks
            .iter()
            .filter(|b| matches!(b.kind, DocKind::Image))
            .collect();
        assert_eq!(image_blocks.len(), 2);
        assert_eq!(image_blocks[1].text, "主展示");
        assert!(
            image_blocks[1]
                .image
                .as_ref()
                .unwrap()
                .url
                .ends_with("hero.gif")
        );
    }
}

pub(crate) fn closed_panel() -> PluginPanel {
    PluginPanel {
        has_message: false,
        message_title: String::new(),
        message: String::new(),
    }
}

fn strings(value: Option<&Value>) -> Option<Vec<String>> {
    value.and_then(Value::as_array).map(|list| {
        list.iter()
            .filter_map(|item| match item {
                Value::String(text) => Some(text.trim().to_string()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect()
    })
}

fn text_of(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

impl ErikaEngine {
    pub(crate) fn plugins_upscalers(&self) -> Vec<PluginShaderItem> {
        if !self.state.features.plugins {
            return Vec::new();
        }
        let mut out = Vec::new();
        for plugin in &self.plugins.installed {
            if !self.plugins.enabled(&plugin.pack.id) || !plugin.pack.unsupported().is_empty() {
                continue;
            }
            for entry in &plugin.pack.upscalers {
                let (group_id, group_name) = if entry.group.is_empty() {
                    (
                        format!("plugin:{}", plugin.pack.id),
                        plugin.pack.name.clone(),
                    )
                } else {
                    (
                        format!("plugin:{}:{}", plugin.pack.id, entry.group),
                        entry.group.clone(),
                    )
                };
                out.push(PluginShaderItem {
                    full_id: format!("plugin:{}:{}", plugin.pack.id, entry.id),
                    plugin_id: plugin.pack.id.clone(),
                    group_id,
                    group_name,
                    name: entry.name.clone(),
                });
            }
        }
        out
    }

    pub(crate) fn plugins_filters(&self) -> Vec<PluginShaderItem> {
        if !self.state.features.plugins {
            return Vec::new();
        }
        let mut out = Vec::new();
        for plugin in &self.plugins.installed {
            if !self.plugins.enabled(&plugin.pack.id) || !plugin.pack.unsupported().is_empty() {
                continue;
            }
            for entry in &plugin.pack.filters {
                let (group_id, group_name) = if entry.group.is_empty() {
                    (
                        format!("plugin:{}", plugin.pack.id),
                        plugin.pack.name.clone(),
                    )
                } else {
                    (
                        format!("plugin:{}:{}", plugin.pack.id, entry.group),
                        entry.group.clone(),
                    )
                };
                out.push(PluginShaderItem {
                    full_id: format!("plugin:{}:{}", plugin.pack.id, entry.id),
                    plugin_id: plugin.pack.id.clone(),
                    group_id,
                    group_name,
                    name: entry.name.clone(),
                });
            }
        }
        out
    }

    pub(crate) fn enabled_picture_plugin_count(&self) -> usize {
        if !self.state.features.plugins {
            return 0;
        }
        self.plugins
            .installed
            .iter()
            .filter(|plugin| {
                self.plugins.enabled(&plugin.pack.id)
                    && plugin.pack.unsupported().is_empty()
                    && plugin.pack.has_picture_shaders()
            })
            .count()
    }

    pub(crate) fn read_plugin_upscaler(&self, full_id: &str) -> Option<(String, Vec<u8>)> {
        self.read_plugin_shader(full_id, true)
    }

    pub(crate) fn read_plugin_filter(&self, full_id: &str) -> Option<(String, Vec<u8>)> {
        self.read_plugin_shader(full_id, false)
    }

    fn read_plugin_shader(&self, full_id: &str, upscaler: bool) -> Option<(String, Vec<u8>)> {
        if !self.state.features.plugins {
            return None;
        }
        let rest = full_id.strip_prefix("plugin:")?;
        let (plugin_id, entry_id) = rest.split_once(':')?;
        if !self.plugins.enabled(plugin_id) {
            return None;
        }
        let plugin = self.plugins.find(plugin_id)?;
        if !plugin.pack.unsupported().is_empty() {
            return None;
        }
        let entries = if upscaler {
            &plugin.pack.upscalers
        } else {
            &plugin.pack.filters
        };
        let entry = entries.iter().find(|entry| entry.id == entry_id)?;
        let path = plugin.dir.join(&entry.file);
        let bytes = std::fs::read(&path).ok()?;
        Some((entry.name.clone(), bytes))
    }

    /// Kick off non-blocking installed-plugin discovery; the market list is
    /// deferred until the user visits Settings › Plugins or taps Refresh.
    fn start_plugins(&mut self) {
        self.plugins.started = true;
        self.plugins.scanning = true;
        self.plugins.saved = Saved::load(&self.db);
        self.plugins.cache = load_plugin_cache(&self.db);
        let running = self.state.features.plugins;
        if running && self.plugins.saved.downloader {
            self.unlock_downloader(true);
        }
        in_background(&self.plugins.inbox, || {
            let scanned = store::installed()
                .into_iter()
                .map(|(pack, dir)| {
                    let image = installed_icon(&pack, &dir);
                    let hints = scan_static_hints(&pack, &dir);
                    (pack, dir, image, hints)
                })
                .collect();
            vec![Done::Scanned(scanned)]
        });
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
    }

    pub(crate) fn ensure_plugins_market(&mut self) {
        if self.plugins.market_loaded || self.plugins.loading {
            return;
        }
        self.refresh_market();
        self.show_plugins();
    }

    fn refresh_market(&mut self) {
        if self.plugins.loading {
            return;
        }
        self.plugins.market_loaded = true;
        self.plugins.loading = true;
        self.plugins.error.clear();
        in_background(&self.plugins.inbox, || {
            let (listings, errors) = store::read_all();
            vec![Done::Market(listings, errors)]
        });
    }

    /// Take in what came back, start what can start, and read what the
    /// plugins' evaluations answered.
    pub(crate) fn plugins_wake(&mut self) {
        if !self.plugins.started {
            self.start_plugins();
        }
        self.check_resolution();
        let done: Vec<Done> = std::mem::take(
            &mut *self
                .plugins
                .inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for done in done {
            match done {
                Done::Scanned(items) => {
                    self.plugins.scanning = false;
                    let running = self.state.features.plugins;
                    for (pack, dir, image, hints) in items {
                        let id = pack.id.clone();
                        if self.plugins.find(&id).is_some() {
                            continue;
                        }
                        self.plugins.installed.push(Installed {
                            pack,
                            dir,
                            image,
                            hints,
                            entries: Vec::new(),
                            block_words: Vec::new(),
                            loaded: false,
                            error: String::new(),
                        });
                    }
                    self.plugins.installed.sort_by(|a, b| {
                        a.pack
                            .priority
                            .cmp(&b.pack.priority)
                            .then(a.pack.id.cmp(&b.pack.id))
                    });
                    self.prune_unsatisfied_enabled_plugins();
                    if running {
                        let enabled_ids: Vec<String> = self
                            .plugins
                            .installed
                            .iter()
                            .filter(|plugin| self.plugins.enabled(&plugin.pack.id))
                            .map(|plugin| plugin.pack.id.clone())
                            .collect();
                        for id in self.plugins.topo_sort_ids(&enabled_ids) {
                            self.activate_scanned_plugin(&id);
                        }
                    }
                    self.apply_extensions();
                    self.refresh_enhancements();
                    self.apply_enhancement();
                    self.apply_filter();
                }
                Done::RuntimeStarted(id, result) => {
                    self.plugins.starting_runtimes.remove(&id);
                    self.plugins.starting_in_flight =
                        self.plugins.starting_in_flight.saturating_sub(1);
                    let still_active = self.state.features.plugins
                        && self.plugins.enabled(&id)
                        && self.plugins.find(&id).is_some();
                    if still_active {
                        match result {
                            Ok(runtime) => {
                                self.plugins.runtimes.insert(id, runtime);
                            }
                            Err(error) if error.contains("not running") => {
                                if !self.plugins.waiting.contains(&id) {
                                    self.plugins.waiting.push(id);
                                }
                            }
                            Err(error) => self.plugin_failed(&id, error),
                        }
                    }
                }
                Done::Market(listings, errors) => {
                    self.plugins.loading = false;
                    self.plugins.listings = listings;
                    self.plugins.error = errors.join("\n");
                }
                Done::Installed(id, result) => {
                    self.plugins.busy.retain(|busy| busy != &id);
                    match result {
                        Ok(pack) => self.installed_plugin(pack),
                        Err(reason) => self.notify(Notice::PluginFailed { reason }),
                    }
                }
                #[cfg(liberika_kernel)]
                Done::Opening(revision, Ok(frames)) => {
                    if self.state.video && self.match_revision == revision {
                        let url = self.current_source().map(|source| source.url.clone());
                        self.plugin_event(
                            "openingProfiled",
                            json!({ "url": url, "frames": frames }),
                        );
                    }
                }
                #[cfg(liberika_kernel)]
                Done::Opening(_, Err(_)) => eprintln!("erika: opening profile unavailable"),
                Done::Resolved(tag, answer) => {
                    let sid = self
                        .plugins
                        .resolution
                        .as_ref()
                        .and_then(|r| r.session_id.clone());
                    self.with_session(sid.as_deref(), |engine| {
                        engine.resolver_fetched(tag, answer);
                    });
                }
                Done::ResolvedDanmaku {
                    revision,
                    name,
                    result,
                } => self.resolved_danmaku_fetched(revision, name, result),
                Done::ResolveTimeout(tag) => {
                    let sid = self
                        .plugins
                        .resolution
                        .as_ref()
                        .filter(|r| r.tag == tag)
                        .map(|r| r.session_id.clone());
                    if let Some(sid) = sid {
                        self.with_session(sid.as_deref(), |engine| {
                            engine.check_resolution();
                        });
                    }
                }
                Done::SourceMetadata(work, report) => self.source_metadata_finished(work, report),
                #[cfg(feature = "bern-module-anime")]
                Done::EpisodeWatched(tag, result) => self.plugin_watch_finished(tag, result),
                Done::Readme(id, readme) => self.readme_read(&id, readme),
                Done::ResourceSearchTimeout(tag) => self.resource_search_timeout(tag),
                Done::Fetched(id, instance, request, answer) => {
                    self.plugin_fetched(&id, instance, request, answer);
                }
                Done::ExternalLoaded(id, instance, request, require_id, source) => {
                    self.plugin_external_loaded(&id, instance, request, &require_id, source);
                }
            }
        }
        self.pump_plugin_starts();
        self.poll_plugins();
        self.drive_source_metadata();
        self.show_plugins();
    }

    /// Hydrate an enabled plugin discovered on cold start without eagerly
    /// booting a Boa JS context unless host-level background work requires it.
    fn activate_scanned_plugin(&mut self, id: &str) {
        let Some(plugin) = self.plugins.find(id) else {
            return;
        };
        if !plugin.pack.unsupported().is_empty() {
            return;
        }
        if plugin.pack.main.is_empty() {
            let is_peer_plugin = plugin.pack.has("agent.peers");
            if let Some(plugin) = self.plugins.find_mut(id) {
                plugin.loaded = true;
                plugin.error.clear();
            }
            #[cfg(feature = "bern-agent")]
            if is_peer_plugin {
                let _ = self.peer_set_enabled_command(true);
            }
            #[cfg(not(feature = "bern-agent"))]
            let _ = is_peer_plugin;
            return;
        }
        let version = plugin.pack.version.clone();
        let fingerprint = plugin.hints.fingerprint;
        let cached = self
            .plugins
            .cache
            .get(id)
            .filter(|meta| meta.version == version && meta.fingerprint == fingerprint)
            .cloned();
        let has_valid_cache = cached.is_some();
        if let Some(meta) = cached {
            if let Some(plugin) = self.plugins.find_mut(id) {
                plugin.entries = meta.entries;
                plugin.block_words = meta.block_words;
            }
            self.plugins
                .extensions
                .insert(id.to_string(), meta.extensions);
        } else {
            let hints = plugin.hints.clone();
            let mut ext = Extensions::default();
            ext.watched_button = hints.watched_button;
            ext.hover_glow = hints.hover_glow;
            ext.quick_select = hints.quick_select;
            if ext != Extensions::default() {
                self.plugins.extensions.insert(id.to_string(), ext);
            }
        }
        let should_boot = self.plugins.find(id).is_some_and(|p| {
            p.is_eager_host(has_valid_cache) || (self.state.video && p.is_playback_plugin())
        });
        if should_boot
            && !self.plugins.runtimes.contains_key(id)
            && !self.plugins.starting_runtimes.contains(id)
            && !self.plugins.waiting.iter().any(|w| w == id)
        {
            self.plugins.waiting.push(id.to_string());
        }
    }

    /// Persist a plugin's lightweight UI/extension metadata to `plugins.cache.v1`
    /// so subsequent cold starts can project its controls with zero Boa VMs.
    fn update_plugin_cache(&mut self, id: &str) {
        let Some(plugin) = self.plugins.find(id) else {
            return;
        };
        if plugin.pack.main.is_empty() || !plugin.loaded {
            return;
        }
        let mut cached_extensions = self.plugins.extensions.get(id).cloned().unwrap_or_default();
        cached_extensions.hud_layout = None;
        cached_extensions.window_drag = false;
        let meta = CachedPluginMeta {
            version: plugin.pack.version.clone(),
            fingerprint: plugin.hints.fingerprint,
            entries: plugin.entries.clone(),
            block_words: plugin.block_words.clone(),
            extensions: cached_extensions,
        };
        if self.plugins.cache.get(id) != Some(&meta) {
            self.plugins.cache.insert(id.to_string(), meta);
            save_plugin_cache(&self.db, &self.plugins.cache);
        }
    }

    /// Lazily start enabled playback/danmaku/overlay JS plugins when video
    /// playback or danmaku loading begins, pulling in their enabled prerequisites
    /// first in dependency order.
    pub(crate) fn ensure_playback_plugins(&mut self) {
        if !self.state.features.plugins {
            return;
        }
        let mut needed: Vec<String> = self
            .plugins
            .installed
            .iter()
            .filter(|plugin| {
                self.plugins.is_enabled_active(&plugin.pack.id)
                    && self.plugins.all_depends_enabled_active(&plugin.pack)
                    && plugin.is_playback_plugin()
            })
            .map(|plugin| plugin.pack.id.clone())
            .collect();
        let mut cursor = 0;
        while cursor < needed.len() {
            let current = needed[cursor].clone();
            cursor += 1;
            if let Some(plugin) = self.plugins.find(&current) {
                for dep in &plugin.pack.plugin_depends {
                    if self.plugins.is_enabled_active(dep) && !needed.contains(dep) {
                        needed.push(dep.clone());
                    }
                }
            }
        }
        let ordered = self.plugins.topo_sort_ids(&needed);
        for id in ordered {
            let Some(plugin) = self.plugins.find(&id) else {
                continue;
            };
            if plugin.pack.main.is_empty()
                || self.plugins.runtimes.contains_key(&id)
                || self.plugins.starting_runtimes.contains(&id)
                || self.plugins.waiting.iter().any(|w| w == &id)
            {
                continue;
            }
            self.plugins.waiting.push(id);
        }
        self.pump_plugin_starts();
    }

    /// Release Boa JS contexts for playback-only plugins when playback closes,
    /// keeping their cached UI/metadata intact so they restart cleanly next play.
    pub(crate) fn recycle_playback_plugins(&mut self) {
        let pending_waiting: Vec<String> = self
            .plugins
            .waiting
            .iter()
            .filter(|id| {
                self.plugins.find(id).is_some_and(|p| p.is_playback_only())
                    && !self
                        .plugins
                        .pending_actions
                        .iter()
                        .any(|(pid, _)| pid == *id)
            })
            .cloned()
            .collect();
        if !pending_waiting.is_empty() {
            self.plugins
                .waiting
                .retain(|id| !pending_waiting.contains(id));
        }
        let ids: Vec<String> = self
            .plugins
            .installed
            .iter()
            .filter(|plugin| {
                let id = plugin.pack.id.as_str();
                plugin.is_playback_only()
                    && self.plugins.runtimes.contains_key(id)
                    && !self.process_running(id)
                    && !self.plugins.tool_calls.values().any(|t| t.plugin_id == id)
                    && !self
                        .plugins
                        .active_resource_search
                        .as_ref()
                        .is_some_and(|s| s.pending_plugins.iter().any(|p| p == id))
                    && !self
                        .plugins
                        .resolution
                        .as_ref()
                        .is_some_and(|r| r.plugin == id)
                    && !self
                        .plugins
                        .pending_actions
                        .iter()
                        .any(|(pid, _)| pid == id)
            })
            .map(|plugin| plugin.pack.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.update_plugin_cache(&id);
            if let Some(mut runtime) = self.plugins.runtimes.remove(&id) {
                runtime.invoke("onDestroy", None, &Value::Null, 0, Purpose::Event);
            }
            if let Some(ext) = self.plugins.extensions.get_mut(&id) {
                ext.hud_layout = None;
                ext.window_drag = false;
            }
            if let Some(plugin) = self.plugins.find_mut(&id) {
                plugin.loaded = false;
            }
        }
        self.show_plugin_menu();
        self.show_plugin_overlays();
    }

    /// Synchronously ensure a single enabled plugin's Boa context is started
    /// and finished loading (used only on rare synchronous hooks like URL
    /// link resolution).
    pub(super) fn ensure_runtime_sync(&mut self, id: &str) -> bool {
        if !self.state.features.plugins || !self.plugins.enabled(id) {
            return false;
        }
        if self.plugins.runtimes.contains_key(id) && self.plugins.find(id).is_some_and(|p| p.loaded)
        {
            return true;
        }
        let (pack, dir) = {
            let Some(plugin) = self.plugins.find(id) else {
                return false;
            };
            if !plugin.pack.unsupported().is_empty() || plugin.pack.main.is_empty() {
                return false;
            }
            (plugin.pack.clone(), plugin.dir.clone())
        };
        if !self.plugins.runtimes.contains_key(id) && !self.plugins.starting_runtimes.contains(id) {
            self.plugins.waiting.retain(|w| w != id);
            let snapshot = self.plugin_snapshot(id);
            match start_runtime_blocking(&pack, &dir, &snapshot) {
                Ok(runtime) => {
                    self.plugins.runtimes.insert(id.to_string(), runtime);
                }
                Err(error) => {
                    self.plugin_failed(id, error);
                    return false;
                }
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.plugins_wake();
            self.plugins.find(id).is_some_and(|p| p.loaded)
                && self.plugins.runtimes.contains_key(id)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                self.plugins_wake();
                if self.plugins.find(id).is_some_and(|p| p.loaded)
                    && self.plugins.runtimes.contains_key(id)
                {
                    return true;
                }
                if self.plugins.find(id).is_some_and(|p| !p.error.is_empty()) {
                    return false;
                }
                if std::time::Instant::now() >= deadline {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }

    /// Queue `id`'s context for startup; declarative shader packs activate
    /// immediately and JavaScript plugins initialize sequentially off-thread so
    /// `engine.wake()` never blocks on script I/O or JS context creation.
    pub(super) fn start_runtime(&mut self, id: &str) {
        let Some(plugin) = self.plugins.find(id) else {
            return;
        };
        if !plugin.pack.unsupported().is_empty() {
            return;
        }
        if plugin.pack.main.is_empty() {
            // Pure declarative shader plugins need no JavaScript runtime.
            if let Some(plugin) = self.plugins.find_mut(id) {
                plugin.loaded = true;
                plugin.error.clear();
            }
            self.refresh_enhancements();
            self.apply_enhancement();
            self.apply_filter();
            return;
        }
        if self.plugins.runtimes.contains_key(id)
            || self.plugins.starting_runtimes.contains(id)
            || self.plugins.waiting.iter().any(|w| w == id)
        {
            return;
        }
        self.plugins.waiting.push(id.to_string());
        self.pump_plugin_starts();
    }

    /// Drain queued JS plugin starts onto a single background worker thread,
    /// starting prerequisite plugins before plugins that depend on them.
    fn pump_plugin_starts(&mut self) {
        if self.plugins.waiting.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.plugins.waiting);
        let queued = self.plugins.topo_sort_ids(&pending);
        let mut js_batch: Vec<(String, Pack, PathBuf, Value)> = Vec::new();
        for id in queued {
            let Some(plugin) = self.plugins.find(&id) else {
                continue;
            };
            if !plugin.pack.unsupported().is_empty()
                || !self.plugins.all_depends_enabled_active(&plugin.pack)
            {
                continue;
            }
            if plugin.pack.main.is_empty() {
                let is_peer_plugin = plugin.pack.has("agent.peers");
                if let Some(plugin) = self.plugins.find_mut(&id) {
                    plugin.loaded = true;
                    plugin.error.clear();
                }
                #[cfg(feature = "bern-agent")]
                if is_peer_plugin {
                    let _ = self.peer_set_enabled_command(true);
                }
                #[cfg(not(feature = "bern-agent"))]
                let _ = is_peer_plugin;
                self.refresh_enhancements();
                self.apply_enhancement();
                self.apply_filter();
                continue;
            }
            if self.plugins.runtimes.contains_key(&id)
                || self.plugins.starting_runtimes.contains(&id)
            {
                continue;
            }
            if cfg!(target_arch = "wasm32") {
                let pack = plugin.pack.clone();
                let dir = plugin.dir.clone();
                let snapshot = self.plugin_snapshot(&id);
                match start_runtime_blocking(&pack, &dir, &snapshot) {
                    Ok(runtime) => {
                        self.plugins.runtimes.insert(id, runtime);
                    }
                    Err(error) if error.contains("not running") => {
                        self.plugins.waiting.push(id);
                    }
                    Err(error) => self.plugin_failed(&id, error),
                }
                continue;
            }
            if self.plugins.starting_in_flight > 0 {
                self.plugins.waiting.push(id);
                continue;
            }
            let pack = plugin.pack.clone();
            let dir = plugin.dir.clone();
            let snapshot = self.plugin_snapshot(&id);
            js_batch.push((id, pack, dir, snapshot));
        }
        if js_batch.is_empty() {
            return;
        }
        self.plugins.starting_in_flight += js_batch.len();
        for (id, ..) in &js_batch {
            self.plugins.starting_runtimes.insert(id.clone());
        }
        let inbox = Arc::downgrade(&self.plugins.inbox);
        let waker = bern::wake::waker();
        let batch_len = js_batch.len();
        let spawned = std::thread::Builder::new()
            .name("erika-plugins-init".into())
            .stack_size(1024 * 1024)
            .spawn(move || {
                for (id, pack, dir, snapshot) in js_batch {
                    let result = start_runtime_blocking(&pack, &dir, &snapshot);
                    if let Some(inbox) = inbox.upgrade() {
                        inbox
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .push(Done::RuntimeStarted(id, result));
                        if let Some(waker) = &waker {
                            waker.wake();
                        }
                    } else {
                        return;
                    }
                }
            });
        if spawned.is_err() {
            self.plugins.starting_in_flight =
                self.plugins.starting_in_flight.saturating_sub(batch_len);
            self.plugins.starting_runtimes.clear();
        }
    }

    fn stop_runtime(&mut self, id: &str) {
        #[cfg(feature = "bern-module-anime")]
        self.plugins.watches.stop(id);
        self.stop_source_metadata(id);
        self.resolver_stopped(id);
        self.resource_search_plugin_stopped(id);
        self.plugin_tool_stopped(id);
        let had_peer_permission = self
            .plugins
            .find(id)
            .is_some_and(|plugin| plugin.pack.has("agent.peers"));
        if let Some(mut runtime) = self.plugins.runtimes.remove(id) {
            // The context goes with it: `pluginOnDestroy` runs if it is quick.
            runtime.invoke("onDestroy", None, &Value::Null, 0, Purpose::Event);
        }
        self.stop_process(id);
        if self.plugins.extensions.remove(id).is_some() {
            self.apply_extensions();
        }
        #[cfg(feature = "bern-agent")]
        if had_peer_permission {
            let any_peer_plugin_running = self.plugins.installed.iter().any(|plugin| {
                plugin.pack.id != id
                    && plugin.pack.has("agent.peers")
                    && self.plugins.enabled(&plugin.pack.id)
                    && (self.plugins.runtimes.contains_key(&plugin.pack.id)
                        || (plugin.pack.main.is_empty() && plugin.loaded))
            });
            if !any_peer_plugin_running {
                let _ = self.peer_set_enabled_command(false);
            }
        }
        #[cfg(not(feature = "bern-agent"))]
        let _ = had_peer_permission;
        if let Some(plugin) = self.plugins.find_mut(id) {
            plugin.loaded = false;
            plugin.entries.clear();
            plugin.block_words.clear();
        }
        self.plugins.waiting.retain(|waiting| waiting != id);
        self.plugins.starting_runtimes.remove(id);
        self.plugins.pending_actions.retain(|(pid, _)| pid != id);
        if let Some((_, _, waiting)) = self.plugins.pending_suggest.as_mut() {
            waiting.remove(id);
        }
        self.show_plugin_menu();
    }

    fn plugin_failed(&mut self, id: &str, error: String) {
        eprintln!("erika: plugin {id}: {error}");
        if let Some(plugin) = self.plugins.find_mut(id) {
            plugin.loaded = false;
            plugin.error = error.clone();
        }
        self.plugins.pending_actions.retain(|(pid, _)| pid != id);
        if let Some((_, _, waiting)) = self.plugins.pending_suggest.as_mut() {
            waiting.remove(id);
        }
        self.resource_search_plugin_failed(id, &error);
    }

    /// What a plugin may read, as its context sees it.
    fn plugin_snapshot(&self, id: &str) -> Value {
        let saved = &self.plugins.saved;
        let pack = self.plugins.find(id).map(|plugin| &plugin.pack);
        let mut snapshot = Map::new();
        let state = PlayerState {
            position: self.state.elapsed,
            duration: self.state.duration,
            status: if !self.state.playing {
                PlayerStatus::Idle
            } else if self.state.paused {
                PlayerStatus::Paused
            } else {
                PlayerStatus::Playing
            },
            has_video: self.state.playing,
            rate: self.plugin_rate(),
        };
        snapshot.insert("player".into(), json!(state));
        snapshot.insert(
            "danmaku.offset".into(),
            json!(self.state.danmaku_settings.delay),
        );
        snapshot.insert(
            "text".into(),
            json!(saved.text.get(id).cloned().unwrap_or_default()),
        );
        snapshot.insert(
            "switch".into(),
            json!(saved.switches.get(id).cloned().unwrap_or_default()),
        );
        snapshot.insert(
            "storage".into(),
            json!(saved.storage.get(id).cloned().unwrap_or_default()),
        );
        snapshot.insert("process.running".into(), json!(self.process_running(id)));
        if pack.is_some_and(|pack| pack.has("library.read")) {
            snapshot.insert("library".into(), self.cached_library_for_plugins());
            snapshot.insert(
                "library.mediaContext".into(),
                match self.plugin_media_context() {
                    Ok(context) => json!({"ok":true,"value":context}),
                    Err(error) => {
                        json!({"ok":false,"error":{"code":error.code,"message":error.message}})
                    }
                },
            );
        }
        Value::Object(snapshot)
    }

    /// The rate playing now.
    fn plugin_rate(&self) -> f64 {
        self.rate()
    }

    /// Invalidate the cached `library.getShows()` snapshot after library,
    /// catalog, matching, or sync mutations.
    pub(crate) fn invalidate_plugin_library_cache(&mut self) {
        self.plugins.library_version = self.plugins.library_version.wrapping_add(1);
        *self
            .plugins
            .library_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    }

    /// Cached version of [`Self::library_for_plugins`] for plugin snapshots.
    /// Avoids full SQLite library scans on hot playback events (`play`,
    /// `pause`, `seek`) while refreshing on catalog/library invalidation or
    /// after [`LIBRARY_CACHE_TTL`].
    fn cached_library_for_plugins(&self) -> Value {
        let version = self.plugins.library_version;
        let now = web_time::Instant::now();
        {
            let cache = self
                .plugins
                .library_cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(entry) = cache.as_ref()
                && entry.version == version
                && now.saturating_duration_since(entry.cached_at) < LIBRARY_CACHE_TTL
            {
                return entry.value.clone();
            }
        }
        let value = self.library_for_plugins();
        let mut cache = self
            .plugins
            .library_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *cache = Some(LibraryCache {
            value: value.clone(),
            cached_at: now,
            version,
        });
        value
    }

    /// The library's shows for `library.getShows()`: their ids, titles and
    /// the folders their files are in.
    fn library_for_plugins(&self) -> Value {
        let mut shows = self.canonical_shows_for_plugins().unwrap_or_default();
        for entry in self.db.entries(None) {
            if entry
                .file
                .is_some_and(|file| self.db.catalog_binding(file).is_ok_and(|b| b.is_some()))
            {
                continue;
            }
            let Some((anime, _)) = entry.matched else {
                continue;
            };
            let show = shows
                .entry(anime.dandanplay_id)
                .or_insert_with(|| (anime.title.clone(), Default::default()));
            if let Some(folder) = bern::files::file_path(&entry.url)
                .and_then(|path| path.parent().map(|folder| folder.display().to_string()))
            {
                show.1.insert(folder);
            }
        }
        Value::Array(
            shows
                .into_iter()
                .map(|(id, (title, folders))| json!({ "id": id, "title": title, "folders": folders }))
                .collect(),
        )
    }

    /// Read what the plugins' evaluations answered.
    fn poll_plugins(&mut self) {
        let waker = runtime::engine_waker();
        let ids: Vec<String> = self.plugins.runtimes.keys().cloned().collect();
        for id in ids {
            let finished = match self.plugins.runtimes.get_mut(&id) {
                Some(runtime) => runtime.finished(&waker),
                None => continue,
            };
            for (purpose, result) in finished {
                self.plugin_answered(&id, purpose, result);
            }
        }
    }

    fn plugin_answered(&mut self, id: &str, purpose: Purpose, result: Result<Value, String>) {
        if let Purpose::ExternalExec(request) = purpose {
            self.plugin_external_executed(id, request, result);
            return;
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(error) => {
                match purpose {
                    Purpose::Load => self.plugin_failed(id, error),
                    Purpose::Action(tag) => {
                        self.plugins.later.remove(&tag);
                        eprintln!("erika: plugin {id}: {error}");
                    }
                    Purpose::Resolve(_)
                    | Purpose::Suggest(_)
                    | Purpose::Danmaku(_)
                    | Purpose::DanmakuRender(_)
                    | Purpose::ResourceSearch(_)
                    | Purpose::Tool(_) => self.plugin_hook_answered(id, purpose, None, Some(error)),
                    _ => eprintln!("erika: plugin {id}: {error}"),
                }
                return;
            }
        };
        let mut words_changed = false;
        let mut entries_changed = false;
        if let Some(plugin) = self.plugins.find_mut(id) {
            if let Some(entries) = reply.get("entries").and_then(Value::as_array)
                && *entries != plugin.entries
            {
                plugin.entries = entries.clone();
                entries_changed = true;
            }
            if let Some(words) = strings(reply.get("blockWords"))
                && words != plugin.block_words
            {
                plugin.block_words = words;
                words_changed = purpose != Purpose::Load;
            }
        }
        if words_changed {
            self.reload_plugin_danmaku();
        }
        let error = reply.get("error").and_then(Value::as_str).map(String::from);
        if purpose == Purpose::Load {
            match &error {
                Some(error) => self.plugin_failed(id, error.clone()),
                None => {
                    if let Some(plugin) = self.plugins.find_mut(id) {
                        plugin.loaded = true;
                        plugin.error.clear();
                    }
                    entries_changed = true;
                    self.resume_source_metadata(id);
                    if !self.plugins.tracks.is_empty() {
                        self.rerun_plugin_danmaku();
                    }
                }
            }
        } else if let Some(error) = &error {
            if matches!(purpose, Purpose::Resolve(_)) {
                eprintln!("erika: plugin {id}: URL resolution failed");
            } else {
                eprintln!("erika: plugin {id}: {error}");
            }
        }
        if entries_changed {
            self.show_plugin_menu();
            self.show_plugin_settings();
            if purpose != Purpose::Load && error.is_none() {
                self.update_plugin_cache(id);
            }
        }
        let pending = reply.get("pending").and_then(Value::as_bool) == Some(true);
        if let Purpose::Action(tag) = purpose
            && !pending
        {
            self.plugins.later.remove(&tag);
            if error.is_none() {
                self.plugin_said(id, reply.get("value"));
                if self
                    .active_danmaku_engine()
                    .is_some_and(|(plugin_id, _)| plugin_id == id)
                {
                    self.reapply_active_danmaku_engine();
                }
            }
        }
        let calls = reply
            .get("calls")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for call in calls {
            let Some(name) = call.get(0).and_then(Value::as_str) else {
                continue;
            };
            let args = call
                .get(1)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            self.apply_plugin_call(id, name, &args);
        }
        if purpose == Purpose::Load && error.is_none() {
            self.update_plugin_cache(id);
            let queued_actions: Vec<String> = {
                let mut matched = Vec::new();
                self.plugins.pending_actions.retain(|(pid, entry)| {
                    if pid == id {
                        matched.push(entry.clone());
                        false
                    } else {
                        true
                    }
                });
                matched
            };
            for entry in queued_actions {
                self.invoke_action(id, &entry);
            }
            let queued_suggest =
                if let Some((tag, name, waiting)) = self.plugins.pending_suggest.as_mut() {
                    if *tag == self.plugins.suggesting && waiting.remove(id) {
                        let result = Some((*tag, name.clone()));
                        if waiting.is_empty() {
                            self.plugins.pending_suggest = None;
                        }
                        result
                    } else {
                        None
                    }
                } else {
                    None
                };
            if let Some((tag, name)) = queued_suggest {
                let torrent = json!({ "name": name });
                let snapshot = self.plugin_snapshot(id);
                self.plugins.invoke(
                    id,
                    "downloadSuggestions",
                    Some(&torrent),
                    &snapshot,
                    tag,
                    Purpose::Suggest(tag),
                );
            }
            self.resource_search_plugin_loaded(id);
            if self.state.video {
                let media = self.plugin_media();
                self.plugin_event_to(id, "videoLoaded", media);
                if self
                    .plugins
                    .extensions
                    .get(id)
                    .is_some_and(|ext| ext.opening > 0.0)
                    && self.plugins.opening_profiled_revision != self.match_revision
                {
                    self.profile_opening();
                }
            }
        }
        if pending && let Some(runtime) = self.plugins.runtimes.get_mut(id) {
            // Drain any `__later` / follow-up calls queued by resolved microtasks
            // after `__erikaReply` returned synchronously.
            runtime.drain();
        }
        if matches!(
            purpose,
            Purpose::Danmaku(_)
                | Purpose::DanmakuRender(_)
                | Purpose::Resolve(_)
                | Purpose::Suggest(_)
                | Purpose::ResourceSearch(_)
                | Purpose::Tool(_)
        ) && !pending
        {
            self.plugin_hook_answered(id, purpose, reply.get("value").cloned(), error);
        }
    }

    /// What `pluginHandleUIAction` answered: `{ type: 'text', title, content }`.
    fn plugin_said(&mut self, id: &str, value: Option<&Value>) {
        let value = match value {
            Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(Value::Null),
            Some(value) => value.clone(),
            None => Value::Null,
        };
        if !value.is_object() || text_of(&value, "type") != "text" {
            return;
        }
        let content = text_of(&value, "content");
        if content.trim().is_empty() {
            return;
        }
        let name = self
            .plugins
            .find(id)
            .map(|p| p.pack.name.clone())
            .unwrap_or_default();
        let title = text_of(&value, "title");
        self.show_plugin_message(if title.is_empty() { name } else { title }, content);
    }

    fn show_plugin_message(&mut self, title: String, message: String) {
        let panel = &mut self.state.plugin_panel;
        panel.has_message = true;
        panel.message_title = title;
        panel.message = message;
    }

    /// Apply a call `id` queued, if it declared the permission for it.
    fn apply_plugin_call(&mut self, id: &str, name: &str, args: &[Value]) {
        if name == "libraryRequest" {
            self.plugin_catalogue_request(id, args);
            return;
        }
        let Some(pack) = self.plugins.find(id).map(|plugin| plugin.pack.clone()) else {
            return;
        };
        if let Some(call) = Call::parse(name, args) {
            if pack.has(call.permission()) {
                self.apply_playback_call(id, call);
            }
            return;
        }
        let text = |index: usize| {
            args.get(index).map_or(String::new(), |value| match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
        };
        let flag = |index: usize| {
            args.get(index).is_some_and(|value| {
                value.as_bool() == Some(true) || value.as_str() == Some("true")
            })
        };
        let saved = &mut self.plugins.saved;
        match name {
            "uiShowToast" if pack.has("ui.dialog") => self.notify(Notice::PluginSays {
                name: pack.name.clone(),
                message: text(0),
            }),
            "uiShowDialog" if pack.has("ui.dialog") => self.show_plugin_message(text(0), text(1)),
            "storageSet" if pack.has("storage") => {
                saved
                    .storage
                    .entry(id.into())
                    .or_default()
                    .insert(text(0), text(1));
                saved.save(&self.db);
            }
            "storageRemove" if pack.has("storage") => {
                saved.storage.entry(id.into()).or_default().remove(&text(0));
                saved.save(&self.db);
            }
            "storageClear" if pack.has("storage") => {
                saved.storage.remove(id);
                saved.save(&self.db);
            }
            "pluginSetTextSetting" => {
                saved
                    .text
                    .entry(id.into())
                    .or_default()
                    .insert(text(0), text(1));
                saved.save(&self.db);
                self.show_plugins();
            }
            "pluginSetSwitchSetting" => {
                saved
                    .switches
                    .entry(id.into())
                    .or_default()
                    .insert(text(0), flag(1));
                saved.save(&self.db);
                self.show_plugins();
            }
            "devLog" => eprintln!("erika: plugin {id}: {}", text(0)),
            "devLogError" => eprintln!("erika: plugin {id}: error: {}", text(0)),
            "systemSetDownloaderEnabled" if pack.has("system.override") => {
                saved.downloader = flag(0);
                saved.save(&self.db);
                self.unlock_downloader(flag(0));
            }
            "processStart" if pack.has("system.override") => self.start_process(id, args),
            "processStop" if pack.has("system.override") => self.stop_process(id),
            "netFetch" if pack.has("network") => self.plugin_fetch(id, args),
            "externalLoad" if pack.has("script.external") => self.plugin_external_load(id, args),
            #[cfg(feature = "bern-module-anime")]
            "librarySetEpisodeWatched" if pack.has("library.write") => {
                if let (Some(anime), Some(episode)) = (
                    args.first().and_then(Value::as_i64),
                    args.get(1).and_then(Value::as_i64),
                ) {
                    self.plugin_mark_watched(id, anime, episode, flag(2));
                } else {
                    self.notify(Notice::OperationFailed {
                        reason: "弹弹play作品或集号不正确".into(),
                    });
                }
            }
            "extendSpeeds" if pack.has("player.control") => {
                let speeds = args
                    .first()
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_f64)
                            .filter(|rate| (0.0625..=16.0).contains(rate))
                            .collect()
                    })
                    .unwrap_or_default();
                self.plugins.extensions.entry(id.into()).or_default().speeds = speeds;
                self.apply_extensions();
            }
            "extendDanmakuColors" if pack.has("danmaku.modify") => {
                let colors = args
                    .first()
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|color| {
                                let hex = text_of(color, "color");
                                let valid = hex.len() == 7
                                    && hex.starts_with('#')
                                    && hex[1..].chars().all(|c| c.is_ascii_hexdigit());
                                valid.then(|| (text_of(color, "name"), hex.to_ascii_uppercase()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.plugins.extensions.entry(id.into()).or_default().colors = colors;
                self.apply_extensions();
            }
            "extendDanmakuHexInput" if pack.has("danmaku.modify") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .hex_input = flag(0);
                self.apply_extensions();
            }
            "extendOpeningProfile" if pack.has("player.control") => {
                let seconds = args
                    .get(1)
                    .and_then(Value::as_f64)
                    .unwrap_or(OPENING_SECONDS);
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .opening = if flag(0) {
                    seconds.clamp(1.0, 60.0)
                } else {
                    0.0
                };
            }
            "extendDownloadQuickSelect" if pack.has("library.read") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .quick_select = flag(0);
                self.apply_extensions();
            }
            "extendWatchedButton" if pack.has("library.write") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .watched_button = flag(0);
                self.apply_extensions();
            }
            "extendHoverGlow" => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .hover_glow = flag(0);
                self.apply_extensions();
            }
            "extendProgressStrip" if pack.has("player.overlay") => {
                self.plugins.extensions.entry(id.into()).or_default().strip =
                    overlays::shown_in(args.first());
                self.apply_extensions();
            }
            "extendDanmakuDensity" if pack.has("player.overlay") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .density = overlays::shown_in(args.first());
                self.apply_extensions();
            }
            "extendPlayerLayout" if pack.has("player.layout") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .hud_layout = overlays::hud_layout_of(args.first());
                self.apply_extensions();
            }
            "extendWindowDrag" if pack.has("player.window_drag") => {
                self.plugins
                    .extensions
                    .entry(id.into())
                    .or_default()
                    .window_drag = overlays::window_drag_of(args.first());
                self.apply_extensions();
            }
            "extendResourceSearch" => self.register_resource_search(id, &pack, args),
            "extendAgentTools" => self.register_agent_tools(id, args),
            "extendDanmakuEngine" if pack.has("danmaku.renderer") => {
                self.register_danmaku_engine(id, &pack, args);
            }
            "danmakuAddTrack" if pack.has("danmaku.modify") => {
                let raw_name = text(0);
                let track_name = if raw_name.trim().is_empty() {
                    pack.name.clone()
                } else {
                    raw_name.trim().to_string()
                };
                match args.get(1) {
                    Some(Value::String(contents)) if !contents.trim().is_empty() => {
                        self.add_plugin_danmaku_track(&track_name, contents);
                    }
                    Some(Value::Array(items)) => {
                        let comments: Vec<liberika_plugin::Comment> = items
                            .iter()
                            .filter_map(liberika_plugin::Comment::from_value)
                            .collect();
                        if !comments.is_empty() {
                            let json = liberika_plugin::comments_json(&comments).to_string();
                            self.add_plugin_danmaku_track(&track_name, &json);
                        }
                    }
                    Some(Value::Object(map)) => {
                        if let Some(items) = map
                            .get("comments")
                            .or_else(|| map.get("items"))
                            .and_then(Value::as_array)
                        {
                            let comments: Vec<liberika_plugin::Comment> = items
                                .iter()
                                .filter_map(liberika_plugin::Comment::from_value)
                                .collect();
                            if !comments.is_empty() {
                                let json = liberika_plugin::comments_json(&comments).to_string();
                                self.add_plugin_danmaku_track(&track_name, &json);
                            }
                        }
                    }
                    _ => {}
                }
            }
            "__later" => self.plugin_later(id, args),
            _ => {}
        }
    }

    fn apply_playback_call(&mut self, id: &str, call: Call) {
        match call {
            Call::Play if self.state.paused => {
                let _ = erika::Commands::toggle_pause(self);
            }
            Call::Pause if self.state.playing && !self.state.paused => {
                let _ = erika::Commands::toggle_pause(self);
            }
            Call::Seek(seconds) if self.state.duration > 0.0 => {
                let _ =
                    erika::Commands::seek(self, (seconds / self.state.duration).clamp(0.0, 1.0));
            }
            Call::SetRate(rate) => self.set_rate_override(Some(rate)),
            Call::ShowDanmaku => {
                let _ = erika::Commands::set_preference(self, "show_danmaku".into(), true);
            }
            Call::HideDanmaku => {
                let _ = erika::Commands::set_preference(self, "show_danmaku".into(), false);
            }
            Call::SetDanmakuOpacity(opacity) => {
                let _ = erika::Commands::set_danmaku_number(self, "opacity".into(), opacity);
            }
            Call::SetDanmakuOffset(seconds) => {
                let _ = erika::Commands::set_danmaku_number(self, "delay".into(), seconds);
            }
            Call::AddFilter(entry) => {
                if !self.plugins.filters.contains(&entry) {
                    self.plugins.filters.push(entry);
                    self.reload_plugin_danmaku();
                }
            }
            Call::RemoveFilter(entry) => {
                let before = self.plugins.filters.len();
                self.plugins.filters.retain(|filter| filter != &entry);
                if self.plugins.filters.len() != before {
                    self.reload_plugin_danmaku();
                }
            }
            Call::ReplaceDanmaku(comments) => self.replace_plugin_danmaku(id, comments),
            _ => {}
        }
    }

    /// Show what the running plugins add to the controls.
    fn apply_extensions(&mut self) {
        self.show_speeds();
        self.state.download_quick_select = self.plugins.extensions().quick_select;
        self.plugin_controls_changed();
        self.show_plugin_overlays();
        self.sync_plugin_extensions_state();
        self.sync_danmaku_engines();
    }

    fn register_danmaku_engine(&mut self, id: &str, pack: &Pack, args: &[Value]) {
        let entry = self.plugins.extensions.entry(id.into()).or_default();
        match args.first() {
            None | Some(Value::Null) | Some(Value::Bool(false)) => {
                entry.danmaku_engines.clear();
            }
            Some(Value::Array(list)) => {
                let mut engines = Vec::new();
                for item in list {
                    if let Some(parsed) = parse_danmaku_engine_entry(item, &pack.name)
                        && !engines
                            .iter()
                            .any(|existing: &DanmakuEngineEntry| existing.id == parsed.id)
                    {
                        engines.push(parsed);
                    }
                }
                entry.danmaku_engines = engines;
            }
            Some(spec) => {
                if let Some(parsed) = parse_danmaku_engine_entry(spec, &pack.name) {
                    if let Some(existing) =
                        entry.danmaku_engines.iter_mut().find(|e| e.id == parsed.id)
                    {
                        existing.name = parsed.name;
                    } else {
                        entry.danmaku_engines.push(parsed);
                    }
                }
            }
        }
        self.apply_extensions();
        if self
            .active_danmaku_engine()
            .is_some_and(|(plugin_id, _)| plugin_id == id)
        {
            self.reapply_active_danmaku_engine();
        }
    }

    /// Return `(plugin_id, engine_id)` if a `danmaku.renderer` plugin engine is
    /// currently selected and enabled; `None` means built-in liberika native.
    pub(crate) fn active_danmaku_engine(&self) -> Option<(String, String)> {
        if !self.state.features.plugins || self.state.danmaku_engine.is_empty() {
            return None;
        }
        let (plugin_id, engine_id) = self.state.danmaku_engine.split_once(':')?;
        if !self.plugins.is_enabled_active(plugin_id) {
            return None;
        }
        if !self
            .plugins
            .find(plugin_id)
            .is_some_and(|p| p.pack.has("danmaku.renderer"))
        {
            return None;
        }
        Some((plugin_id.to_string(), engine_id.to_string()))
    }

    /// Rebuild `state.danmaku_engines` and fall back to built-in liberika
    /// native (`""`) if the previously selected engine plugin was disabled or
    /// uninstalled.
    pub(crate) fn sync_danmaku_engines(&mut self) {
        let mut options = vec![DanmakuEngineOption {
            id: String::new(),
            name: "默认（liberika 原生）".into(),
        }];
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                if !self.plugins.is_enabled_active(&plugin.pack.id)
                    || !plugin.pack.has("danmaku.renderer")
                {
                    continue;
                }
                let Some(ext) = self.plugins.extensions.get(&plugin.pack.id) else {
                    continue;
                };
                for engine in &ext.danmaku_engines {
                    let full_id = format!("{}:{}", plugin.pack.id, engine.id);
                    if !options.iter().any(|existing| existing.id == full_id) {
                        options.push(DanmakuEngineOption {
                            id: full_id,
                            name: engine.name.clone(),
                        });
                    }
                }
            }
        }
        self.state.danmaku_engines = options;
        self.state.has_danmaku_engines = self.state.danmaku_engines.len() > 1;
        if !self.state.danmaku_engine.is_empty()
            && !self
                .state
                .danmaku_engines
                .iter()
                .any(|o| o.id == self.state.danmaku_engine)
        {
            let owner = self
                .state
                .danmaku_engine
                .split_once(':')
                .map(|(plugin_id, _)| plugin_id);
            let owner_pending = self.plugins.scanning
                || (self.state.features.plugins
                    && owner.is_some_and(|p| {
                        self.plugins.is_enabled_active(p)
                            && (self.plugins.waiting.iter().any(|w| w == p)
                                || self.plugins.starting_runtimes.contains(p))
                    }));
            if !owner_pending {
                self.state.danmaku_engine.clear();
                self.reapply_active_danmaku_engine();
            }
        }
    }

    pub(crate) fn set_danmaku_engine_command(&mut self, id: String) -> Result<(), CommandError> {
        let id = id.trim().to_string();
        if !id.is_empty()
            && !self
                .state
                .danmaku_engines
                .iter()
                .any(|option| option.id == id)
        {
            return Err(CommandError::new(
                "unknown_danmaku_engine",
                format!("没有弹幕引擎 {id}"),
            ));
        }
        self.state.danmaku_engine = id.clone();
        self.db
            .set_setting("danmaku.engine", (!id.is_empty()).then_some(id.as_str()));
        self.reapply_active_danmaku_engine();
        Ok(())
    }

    /// The account sync brought what was kept of the plugins from another
    /// device: those turned on there run here, from the market when they
    /// are not installed yet.
    pub(crate) fn plugins_restored(&mut self) {
        if !self.plugins.started {
            return;
        }
        let saved = Saved::load(&self.db);
        if saved == self.plugins.saved {
            return;
        }
        // With plugins turned off, what came is kept for when they run.
        if !self.state.features.plugins {
            self.plugins.saved = saved;
            return;
        }
        let ids: Vec<String> = self.plugins.runtimes.keys().cloned().collect();
        for id in ids {
            self.stop_runtime(&id);
        }
        self.plugins.extensions.clear();
        self.plugins.saved = saved;
        self.unlock_downloader(self.plugins.saved.downloader);
        let ordered_enabled = self.plugins.topo_sort_ids(&self.plugins.saved.enabled);
        for id in ordered_enabled {
            if self.plugins.find(&id).is_some() {
                if self
                    .plugins
                    .find(&id)
                    .is_some_and(|p| self.plugins.all_depends_enabled_active(&p.pack))
                {
                    self.activate_scanned_plugin(&id);
                }
            } else if self
                .plugins
                .listings
                .iter()
                .any(|listing| listing.pack.id == id)
            {
                let _ = self.install_plugin_command(id);
            }
        }
        self.pump_plugin_starts();
        self.apply_extensions();
        self.rerun_plugin_danmaku();
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
        self.show_plugins();
    }

    /// Plugins turned on or off among the optional features: off stops every
    /// plugin and takes back what they changed, keeping what is installed
    /// and which are turned on; on starts those again.
    pub(crate) fn set_plugins_running(&mut self, running: bool) {
        if !self.plugins.started {
            return;
        }
        if running {
            if self.plugins.saved.downloader {
                self.unlock_downloader(true);
            }
            self.prune_unsatisfied_enabled_plugins();
            let ordered_enabled = self.plugins.topo_sort_ids(&self.plugins.saved.enabled);
            for id in ordered_enabled {
                self.activate_scanned_plugin(&id);
            }
            self.pump_plugin_starts();
            self.apply_extensions();
        } else {
            self.plugins.waiting.clear();
            self.plugins.starting_runtimes.clear();
            self.plugins.pending_actions.clear();
            self.plugins.pending_suggest = None;
            let ids: Vec<String> = self.plugins.runtimes.keys().cloned().collect();
            for id in ids {
                self.stop_runtime(&id);
            }
            self.plugins.extensions.clear();
            for plugin in &mut self.plugins.installed {
                if plugin.pack.main.is_empty() {
                    plugin.loaded = false;
                } else {
                    plugin.entries.clear();
                    plugin.block_words.clear();
                }
            }
            self.plugins.waiting.clear();
            self.apply_extensions();
            if self.plugins.saved.downloader {
                self.unlock_downloader(false);
            }
        }
        self.rerun_plugin_danmaku();
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
        self.show_plugins();
    }

    /// Show the downloader where Erika hides it, or hide it again: the
    /// downloads module comes on with it.
    fn unlock_downloader(&mut self, unlocked: bool) {
        let was_hidden = crate::settings::downloader_hidden();
        crate::settings::set_downloader_unlocked(unlocked);
        self.state.downloader_unlocked = unlocked;
        self.state.downloads_hidden = crate::settings::downloader_hidden();
        if was_hidden != self.state.downloads_hidden && cfg!(feature = "bern-module-downloads") {
            let _ =
                erika::Commands::set_module(self, "downloads".into(), !self.state.downloads_hidden);
        }
    }

    /// Measure the first seconds of what opened, when a running plugin
    /// asked to: only where liberika plays files.
    pub(crate) fn profile_opening(&mut self) {
        let seconds = self.plugins.extensions().opening;
        if seconds <= 0.0 {
            return;
        }
        let Some(url) = self.source.as_ref().map(|source| source.url.clone()) else {
            return;
        };
        self.plugins.opening_profiled_revision = self.match_revision;
        #[cfg(liberika_kernel)]
        {
            let revision = self.match_revision;
            let config = self.engine_config();
            let mut request = liberika::MediaRequest::new(url);
            request.http_headers = self.source_headers.clone();
            request.http_proxy = config.http_proxy;
            request.http_read_ahead_bytes = config.http_read_ahead_bytes;
            request.http_back_buffer_bytes = config.http_back_buffer_bytes;
            in_background(&self.plugins.inbox, move || {
                let profile =
                    liberika::opening::opening_profile_with_request(&request, seconds, 4.0)
                        .map(|frames| json!(frames));
                vec![Done::Opening(revision, profile)]
            });
        }
        #[cfg(not(liberika_kernel))]
        let _ = (url, seconds);
    }

    /// What plays, as `videoLoaded`, `play` and `pause` describe it.
    pub(crate) fn plugin_media(&self) -> Value {
        json!({
            "title": self.state.title,
            "url": self.current_source().map(|source| source.url.clone()),
            "duration": self.state.duration,
            "position": self.state.elapsed,
        })
    }

    fn plugin_event_to(&mut self, id: &str, name: &str, mut data: Value) {
        let snapshot = self.plugin_snapshot(id);
        // Reuse the permission-filtered snapshot: the event and getMediaContext
        // must not observe different catalogue commits or leak it without read access.
        if matches!(
            name,
            "videoLoaded" | "play" | "pause" | "seek" | "mediaChanged"
        ) {
            catalog::attach_context(&mut data, &snapshot);
        }
        let event = json!({ "name": name, "data": data });
        if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
            runtime.invoke("onEvent", Some(&event), &snapshot, 0, Purpose::Event);
        }
    }

    /// Send what happened to every running plugin: `pluginOnEvent`.
    pub(crate) fn plugin_event(&mut self, name: &str, data: Value) {
        let ids: Vec<String> = self.plugins.runtimes.keys().cloned().collect();
        for id in ids {
            self.plugin_event_to(&id, name, data.clone());
        }
    }

    /// The plugins asked for something that answers later, by `net.fetch`.
    fn plugin_fetch(&mut self, id: &str, args: &[Value]) {
        let Some(request) = args.first().and_then(Value::as_u64) else {
            return;
        };
        let Some(runtime) = self.plugins.runtimes.get(id) else {
            return;
        };
        if runtime.fetches.contains_key(&request) {
            return;
        }
        let instance = runtime.instance;
        if runtime.fetches.len() >= 16 {
            let snapshot = self.plugin_snapshot(id);
            self.plugins.runtimes.get_mut(id).unwrap().settle(
                request,
                Err("插件同时请求过多".into()),
                &snapshot,
            );
            return;
        }
        let url = args.get(1).and_then(Value::as_str).unwrap_or_default();
        let options = args.get(2).unwrap_or(&Value::Null);
        let owner = id.to_string();
        let pending = http::start(
            http::Request::fetch(url, options),
            completion(&self.plugins.inbox, move |answer| {
                Done::Fetched(owner, instance, request, answer)
            }),
        );
        self.plugins
            .runtimes
            .get_mut(id)
            .unwrap()
            .fetches
            .insert(request, pending);
    }

    fn plugin_fetched(
        &mut self,
        id: &str,
        instance: u64,
        request: u64,
        answer: Result<Value, String>,
    ) {
        let allowed = self.state.features.plugins
            && self.plugins.enabled(id)
            && self.plugins.find(id).is_some_and(|p| p.pack.has("network"));
        let Some(runtime) = self
            .plugins
            .runtimes
            .get_mut(id)
            .filter(|r| r.instance == instance)
        else {
            return;
        };
        if runtime.fetches.remove(&request).is_none() {
            return;
        }
        // A load handler may await net.fetch before `loaded` becomes true.
        let answer = if allowed {
            answer
        } else {
            Err("插件网络权限已撤销".into())
        };
        let snapshot = self.plugin_snapshot(id);
        self.plugins
            .runtimes
            .get_mut(id)
            .unwrap()
            .settle(request, answer, &snapshot);
    }

    /// Load a SHA-256-verified external script declared in `pack.requires`.
    fn plugin_external_load(&mut self, id: &str, args: &[Value]) {
        let Some(request) = args.first().and_then(Value::as_u64) else {
            return;
        };
        let require_id = args
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let Some(runtime) = self.plugins.runtimes.get(id) else {
            return;
        };
        if runtime.external_loads.contains_key(&request) {
            return;
        }
        let instance = runtime.instance;
        if runtime.loaded_externals.contains(&require_id) {
            let snapshot = self.plugin_snapshot(id);
            if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                runtime.settle(request, Ok(json!(true)), &snapshot);
            }
            return;
        }
        let Some(plugin) = self.plugins.find(id) else {
            return;
        };
        let Some(req) = plugin
            .pack
            .requires
            .iter()
            .find(|item| item.id == require_id)
            .cloned()
        else {
            let snapshot = self.plugin_snapshot(id);
            if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                runtime.settle(
                    request,
                    Err(format!("pack.json 未声明外部脚本「{require_id}」")),
                    &snapshot,
                );
            }
            return;
        };
        let folder = plugin.dir.clone();
        if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
            runtime.external_loads.insert(request, require_id.clone());
        }
        let owner = id.to_string();
        let finish = completion(&self.plugins.inbox, move |source| {
            Done::ExternalLoaded(owner, instance, request, require_id, source)
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::Builder::new()
                .name("erika-plugin-ext".into())
                .spawn(move || {
                    finish(store::load_verified_external(&folder, &req));
                })
                .ok();
        }
        #[cfg(target_arch = "wasm32")]
        {
            finish(store::load_verified_external(&folder, &req));
        }
    }

    fn plugin_external_loaded(
        &mut self,
        id: &str,
        instance: u64,
        request: u64,
        require_id: &str,
        source: Result<String, String>,
    ) {
        let allowed = self.state.features.plugins
            && self.plugins.enabled(id)
            && self
                .plugins
                .find(id)
                .is_some_and(|p| p.pack.has("script.external"));
        let Some(runtime) = self
            .plugins
            .runtimes
            .get_mut(id)
            .filter(|r| r.instance == instance && r.external_loads.contains_key(&request))
        else {
            return;
        };
        if !allowed {
            runtime.external_loads.remove(&request);
            let snapshot = self.plugin_snapshot(id);
            if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                runtime.settle(request, Err("插件外部脚本权限已撤销".into()), &snapshot);
            }
            return;
        }
        if runtime.loaded_externals.contains(require_id) {
            runtime.external_loads.remove(&request);
            let snapshot = self.plugin_snapshot(id);
            if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                runtime.settle(request, Ok(json!(true)), &snapshot);
            }
            return;
        }
        match source {
            Ok(code) => {
                runtime.eval_external(request, code);
            }
            Err(error) => {
                runtime.external_loads.remove(&request);
                let snapshot = self.plugin_snapshot(id);
                if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                    runtime.settle(request, Err(error), &snapshot);
                }
            }
        }
    }

    fn plugin_external_executed(&mut self, id: &str, request: u64, result: Result<Value, String>) {
        let Some(require_id) = self
            .plugins
            .runtimes
            .get_mut(id)
            .and_then(|runtime| runtime.external_loads.remove(&request))
        else {
            return;
        };
        let answer = match result {
            Ok(_) => {
                if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
                    runtime.loaded_externals.insert(require_id);
                }
                Ok(json!(true))
            }
            Err(error) => Err(error),
        };
        let snapshot = self.plugin_snapshot(id);
        if let Some(runtime) = self.plugins.runtimes.get_mut(id) {
            runtime.settle(request, answer, &snapshot);
        }
    }

    /// A handler's promise settled: an action's text, or a hook's result.
    fn plugin_later(&mut self, id: &str, args: &[Value]) {
        let tag = args.first().and_then(Value::as_u64).unwrap_or(0);
        let value = args.get(1).cloned();
        let error = args.get(2).and_then(Value::as_str).map(String::from);
        if tag == 0 {
            if let Some(error) = error {
                eprintln!("erika: plugin {id}: {error}");
            }
            return;
        }
        if let Some(purpose) = self.plugins.later.get(&tag).cloned() {
            match purpose {
                Purpose::Action(action_tag) => {
                    self.plugins.later.remove(&action_tag);
                    if let Some(error) = error {
                        eprintln!("erika: plugin {id}: {error}");
                    } else {
                        self.plugin_said(id, value.as_ref());
                        if self
                            .active_danmaku_engine()
                            .is_some_and(|(plugin_id, _)| plugin_id == id)
                        {
                            self.reapply_active_danmaku_engine();
                        }
                    }
                }
                other => self.plugin_hook_answered(id, other, value, error),
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
    fn start_process(&mut self, id: &str, args: &[Value]) {
        self.stop_process(id);
        let Some(program) = args
            .first()
            .and_then(Value::as_str)
            .filter(|p| !p.trim().is_empty())
        else {
            return;
        };
        let mut command = std::process::Command::new(program);
        command.args(strings(args.get(1)).unwrap_or_default());
        if let Some(env) = args.get(2).and_then(Value::as_object) {
            for (key, value) in env {
                if let Some(value) = value.as_str() {
                    command.env(key, value);
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let window_mode = args
                .get(3)
                .and_then(|v| v.get("window"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or_default();
            if matches!(window_mode, "minimized" | "hidden") {
                command.creation_flags(CREATE_NO_WINDOW);
            }
        }
        match command.spawn() {
            Ok(child) => {
                self.plugins.processes.insert(id.to_string(), child);
            }
            Err(error) => eprintln!("erika: plugin {id}: {program}: {error}"),
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    fn start_process(&mut self, id: &str, _args: &[Value]) {
        eprintln!("erika: plugin {id}: programs cannot be started here");
    }

    fn stop_process(&mut self, id: &str) {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        if let Some(mut child) = self.plugins.processes.remove(id) {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = id;
    }

    fn process_running(&self, id: &str) -> bool {
        #[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
        return self.plugins.processes.contains_key(id);
        #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
        {
            let _ = id;
            false
        }
    }

    /// Disable any persisted enabled plugin whose `pluginDepends` prerequisites
    /// are no longer installed or enabled (fixed-point across transitive chains).
    fn prune_unsatisfied_enabled_plugins(&mut self) {
        let mut changed = false;
        loop {
            let invalid: Vec<String> = self
                .plugins
                .installed
                .iter()
                .filter(|plugin| {
                    self.plugins.enabled(&plugin.pack.id)
                        && !self.plugins.all_depends_enabled_active(&plugin.pack)
                })
                .map(|plugin| plugin.pack.id.clone())
                .collect();
            if invalid.is_empty() {
                break;
            }
            for id in invalid {
                self.plugins.saved.enabled.retain(|on| on != &id);
                self.stop_runtime(&id);
                changed = true;
            }
        }
        if changed {
            self.plugins.saved.save(&self.db);
        }
    }

    /// Cascade-disable every enabled plugin that directly or transitively depends
    /// on `target_id`. Returns the human-readable names of the disabled dependents.
    fn disable_enabled_dependents(&mut self, target_id: &str) -> Vec<String> {
        let dependents = self.plugins.enabled_dependents_of(target_id);
        let mut disabled_names = Vec::with_capacity(dependents.len());
        for dep_id in dependents {
            let dep_name = self.plugins.plugin_display_name(&dep_id);
            self.plugins.saved.enabled.retain(|on| on != &dep_id);
            self.stop_runtime(&dep_id);
            if self
                .plugins
                .find(&dep_id)
                .is_some_and(|plugin| plugin.pack.has("system.override"))
            {
                self.plugins.saved.downloader = false;
                self.unlock_downloader(false);
            }
            disabled_names.push(dep_name);
        }
        disabled_names
    }

    /// Turn a prerequisite plugin's `"show"` switch back on when a dependent
    /// plugin (such as `erika.mpv_layout` depending on `erika.progress_strip`)
    /// is installed, enabled, or turned on, so previously hidden prerequisites
    /// appear instead of leaving the dependent feature without its required overlay.
    pub(super) fn ensure_depend_show_switches(&mut self, id: &str) {
        let mut queue = Vec::new();
        let mut seen = HashSet::new();
        if let Some(plugin) = self.plugins.find(id) {
            for dep in &plugin.pack.plugin_depends {
                if seen.insert(dep.clone()) {
                    queue.push(dep.clone());
                }
            }
        }
        let mut cursor = 0;
        while cursor < queue.len() {
            let dep = queue[cursor].clone();
            cursor += 1;
            if let Some(plugin) = self.plugins.find(&dep) {
                for transitive in &plugin.pack.plugin_depends {
                    if seen.insert(transitive.clone()) {
                        queue.push(transitive.clone());
                    }
                }
            }
        }
        let mut reactivate = Vec::new();
        for dep in queue {
            if self
                .plugins
                .saved
                .switches
                .get(&dep)
                .and_then(|values| values.get("show"))
                .copied()
                == Some(false)
            {
                self.plugins
                    .saved
                    .switches
                    .entry(dep.clone())
                    .or_default()
                    .insert("show".into(), true);
                reactivate.push(dep);
            }
        }
        if reactivate.is_empty() {
            return;
        }
        self.plugins.saved.save(&self.db);
        self.show_plugin_menu();
        self.show_plugin_settings();
        for dep in reactivate {
            if self.state.features.plugins && self.plugins.enabled(&dep) {
                self.invoke_action(&dep, "show");
            }
        }
    }

    fn installed_plugin(&mut self, pack: Pack) {
        let id = pack.id.clone();
        let name = pack.name.clone();
        let was_enabled = self.plugins.enabled(&id);
        self.stop_runtime(&id);
        let dir = store::folder()
            .map(|folder| folder.join(&id))
            .unwrap_or_default();
        let image = installed_icon(&pack, &dir);
        let hints = scan_static_hints(&pack, &dir);
        self.plugins.installed.retain(|plugin| plugin.pack.id != id);
        self.plugins.installed.push(Installed {
            pack,
            dir,
            image,
            hints,
            entries: Vec::new(),
            block_words: Vec::new(),
            loaded: false,
            error: String::new(),
        });
        self.plugins.installed.sort_by(|a, b| {
            a.pack
                .priority
                .cmp(&b.pack.priority)
                .then(a.pack.id.cmp(&b.pack.id))
        });
        let depends_ready = self
            .plugins
            .find(&id)
            .is_some_and(|plugin| self.plugins.all_depends_enabled_active(&plugin.pack));
        // A new plugin is turned on when its prerequisites are enabled; an update
        // keeps its switch only while its prerequisites remain satisfied.
        if !was_enabled && !self.plugins.saved.enabled.contains(&id) {
            if depends_ready {
                self.plugins.saved.enabled.push(id.clone());
                self.plugins.saved.save(&self.db);
            }
        } else if was_enabled && !depends_ready {
            self.plugins.saved.enabled.retain(|on| on != &id);
            self.plugins.saved.save(&self.db);
        }
        if self.plugins.enabled(&id) {
            self.ensure_depend_show_switches(&id);
            self.start_runtime(&id);
        }
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
        self.notify(Notice::PluginAdded { name });
    }

    /// The market and the installed plugins as the page lists them.
    pub(crate) fn show_plugins(&mut self) {
        let host = self.state.version.clone();
        let mut all: Vec<Plugin> = Vec::new();
        for plugin in &self.plugins.installed {
            let listed = self
                .plugins
                .listings
                .iter()
                .find(|l| l.pack.id == plugin.pack.id);
            all.push(self.plugin_row(&plugin.pack, Some(plugin), listed, &host));
        }
        for listing in &self.plugins.listings {
            if self.plugins.find(&listing.pack.id).is_none() {
                all.push(self.plugin_row(&listing.pack, None, Some(listing), &host));
            }
        }
        self.state.installed_count = self.plugins.installed.len() as i64;
        // The page open shows the plugin as it is now: installed, turned on.
        if let Some(open) = &self.state.plugin_info.plugin
            && let Some(now) = all.iter().find(|plugin| plugin.id == open.id)
        {
            self.state.plugin_info.plugin = Some(now.clone());
        }
        self.state.plugins = all
            .into_iter()
            .filter(|plugin| {
                (self.state.plugin_category == PluginCategory::All
                    || plugin.category == self.state.plugin_category)
                    && (self.state.plugin_tab == PluginTab::Market || plugin.installed)
            })
            .collect();
        self.state.plugins_loading = self.plugins.loading;
        self.state.plugins_starting = !self.plugins.waiting.is_empty();
        self.state.plugins_error = self.plugins.error.clone();
        self.show_plugin_settings();
    }

    fn plugin_row(
        &self,
        pack: &Pack,
        installed: Option<&Installed>,
        listing: Option<&store::Listing>,
        host: &str,
    ) -> Plugin {
        let image = match installed {
            Some(plugin) => plugin
                .image
                .clone()
                .or_else(|| installed_icon(pack, &plugin.dir))
                .or_else(|| listing.and_then(|l| l.image.clone()).map(MediaSource::new)),
            None => listing.and_then(|l| l.image.clone()).map(MediaSource::new),
        };
        let github = [
            pack.github.as_str(),
            listing.map(|l| l.pack.github.as_str()).unwrap_or(""),
        ]
        .into_iter()
        .map(str::trim)
        .find(|url| url.starts_with("https://") || url.starts_with("http://"))
        .map(String::from)
        .unwrap_or_else(|| {
            if pack.id.starts_with("erika.") {
                format!(
                    "https://github.com/AimesSoft/erika_plugins/tree/main/plugins/{}",
                    pack.id
                )
            } else {
                String::new()
            }
        });
        let mut unsupported: Vec<String> =
            pack.unsupported().iter().map(|s| s.to_string()).collect();
        if !pack.fits(host) {
            unsupported.push(format!(
                "需要 Erika {} 或更新版本",
                pack.min_host.as_deref().unwrap_or_default()
            ));
        }
        let mut depends = Vec::with_capacity(pack.plugin_depends.len());
        let mut missing_names = Vec::new();
        let mut disabled_names = Vec::new();
        for dep_id in &pack.plugin_depends {
            let dep_installed = self.plugins.find(dep_id).is_some();
            let dep_enabled = dep_installed && self.plugins.enabled(dep_id);
            let dep_name = self.plugins.plugin_display_name(dep_id);
            if !dep_installed {
                missing_names.push(dep_name.clone());
            } else if !dep_enabled {
                disabled_names.push(dep_name.clone());
            }
            depends.push(PluginDepend {
                id: dep_id.clone(),
                name: dep_name,
                installed: dep_installed,
                enabled: dep_enabled,
            });
        }
        Plugin {
            id: pack.id.clone(),
            name: pack.name.clone(),
            author: pack.author.clone(),
            description: pack.description.clone(),
            version: pack.version.clone(),
            tags: pack
                .tags()
                .into_iter()
                .map(|permission| PluginTag {
                    id: format!("{permission:?}"),
                    permission,
                })
                .collect(),
            category: pack.category.clone(),
            icon: pack.icon.clone(),
            image,
            github,
            installed: installed.is_some(),
            enabled: installed.is_some() && self.plugins.enabled(&pack.id),
            loaded: installed.is_some_and(|plugin| plugin.loaded),
            update: installed.is_some()
                && listing.is_some_and(|listing| pack::newer(&listing.pack.version, &pack.version)),
            busy: self.plugins.busy.contains(&pack.id),
            unsupported: unsupported.join("；"),
            error: installed
                .map(|plugin| plugin.error.clone())
                .unwrap_or_default(),
            // What goes in the player menu is not on the plugin's page.
            has_settings: installed.is_some_and(|plugin| {
                plugin.entries.iter().any(|entry| !overlays::in_menu(entry))
                    || (plugin.entries.is_empty()
                        && !plugin.loaded
                        && self.plugins.enabled(&plugin.pack.id)
                        && plugin.hints.has_settings_ui)
            }),
            depends,
            missing_depends: missing_names.join("、"),
            disabled_depends: disabled_names.join("、"),
        }
    }

    /// Lazily boot enabled dormant plugins that declare settings UI entries
    /// and do not yet have cached `pluginUIEntries` when the user visits a
    /// native settings page.
    pub(crate) fn ensure_settings_plugins_for(&mut self, page: SettingsPage) {
        if !self.state.features.plugins || page == SettingsPage::Plugins {
            return;
        }
        let ids: Vec<String> = self
            .plugins
            .installed
            .iter()
            .filter(|plugin| {
                self.plugins.enabled(&plugin.pack.id)
                    && plugin.pack.unsupported().is_empty()
                    && !plugin.pack.main.is_empty()
                    && plugin.entries.is_empty()
                    && !plugin.loaded
                    && plugin.hints.has_settings_ui
                    && !self.plugins.runtimes.contains_key(&plugin.pack.id)
                    && !self.plugins.starting_runtimes.contains(&plugin.pack.id)
                    && !self.plugins.waiting.iter().any(|w| w == &plugin.pack.id)
            })
            .map(|plugin| plugin.pack.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.plugins.waiting.push(id);
        }
        self.pump_plugin_starts();
    }

    /// Map a `pluginUIEntries` item to its target native `SettingsPage`,
    /// falling back to the plugin's category for legacy / third-party scripts
    /// that omit `placement` / `target`.
    fn settings_page_for(entry: &Value, category: &PluginCategory) -> SettingsPage {
        let raw = text_of(entry, "placement");
        let placement = if raw.trim().is_empty() {
            text_of(entry, "target")
        } else {
            raw
        };
        match placement.trim().to_ascii_lowercase().as_str() {
            "settings.general" => SettingsPage::General,
            "settings.appearance" => SettingsPage::Appearance,
            "settings.player" => SettingsPage::Player,
            "settings.danmaku" => SettingsPage::Danmaku,
            "settings.library" => SettingsPage::Library,
            "settings.downloads" => SettingsPage::Downloads,
            "settings.remote" => SettingsPage::Remote,
            "settings.enhance" => SettingsPage::Enhance,
            _ => match category {
                PluginCategory::Danmaku => SettingsPage::Danmaku,
                PluginCategory::Appearance => SettingsPage::Appearance,
                PluginCategory::Picture => SettingsPage::Enhance,
                PluginCategory::Tools | PluginCategory::All => SettingsPage::General,
            },
        }
    }

    /// Project every enabled plugin's non-player-menu `pluginUIEntries` into
    /// native `SettingsPage` sections (`state.plugin_settings`).
    pub(crate) fn show_plugin_settings(&mut self) {
        if !self.state.features.plugins {
            if !self.state.plugin_settings.is_empty() {
                self.state.plugin_settings.clear();
            }
            return;
        }
        let mut sections: Vec<(i64, String, PluginSettingSection)> = Vec::new();
        for plugin in &self.plugins.installed {
            let id = &plugin.pack.id;
            if !self.plugins.enabled(id) || !plugin.pack.unsupported().is_empty() {
                continue;
            }
            let saved_text = self.plugins.saved.text.get(id);
            let saved_switch = self.plugins.saved.switches.get(id);
            let mut by_page: Vec<(SettingsPage, Vec<PluginSettingEntry>)> = Vec::new();
            for entry in plugin
                .entries
                .iter()
                .filter(|entry| !overlays::in_menu(entry))
            {
                let entry_id = text_of(entry, "id");
                let raw_title = text_of(entry, "title");
                let label = if raw_title.trim().is_empty() {
                    text_of(entry, "label")
                } else {
                    raw_title
                };
                if entry_id.is_empty() || label.is_empty() || entry.get("colorSetting").is_some() {
                    continue;
                }
                let (kind, checked, value, prompt, options) = if let Some(setting) =
                    entry.get("selectSetting").filter(|v| v.is_object())
                {
                    let options: Vec<PluginSettingOption> = setting
                        .get("options")
                        .and_then(Value::as_array)
                        .map(|list| {
                            list.iter()
                                .filter_map(|item| {
                                    let opt_val = text_of(item, "value");
                                    if opt_val.is_empty() {
                                        return None;
                                    }
                                    let opt_label = text_of(item, "label");
                                    Some(PluginSettingOption {
                                        label: if opt_label.is_empty() {
                                            opt_val.clone()
                                        } else {
                                            opt_label
                                        },
                                        value: opt_val,
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let fallback = {
                        let def = text_of(setting, "default");
                        if !def.is_empty() {
                            def
                        } else {
                            options.first().map(|o| o.value.clone()).unwrap_or_default()
                        }
                    };
                    let current = saved_text
                        .and_then(|values| values.get(&entry_id).cloned())
                        .unwrap_or(fallback);
                    (
                        PluginSettingKind::Select,
                        false,
                        current,
                        String::new(),
                        options,
                    )
                } else if let Some(setting) = entry.get("textSetting").filter(|v| v.is_object()) {
                    let secret = setting
                        .get("secret")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let current = saved_text
                        .and_then(|values| values.get(&entry_id).cloned())
                        .unwrap_or_else(|| text_of(setting, "default"));
                    let raw_hint = text_of(setting, "hintText");
                    let prompt = if raw_hint.is_empty() {
                        text_of(setting, "placeholder")
                    } else {
                        raw_hint
                    };
                    let kind = if secret {
                        PluginSettingKind::Secret
                    } else {
                        PluginSettingKind::Text
                    };
                    (kind, false, current, prompt, Vec::new())
                } else if let Some(enabled) = entry.get("enabled").filter(|v| v.is_boolean()) {
                    let checked = saved_switch
                        .and_then(|values| values.get(&entry_id).copied())
                        .unwrap_or_else(|| enabled.as_bool().unwrap_or(false));
                    (
                        PluginSettingKind::Switch,
                        checked,
                        String::new(),
                        String::new(),
                        Vec::new(),
                    )
                } else {
                    (
                        PluginSettingKind::Action,
                        false,
                        String::new(),
                        String::new(),
                        Vec::new(),
                    )
                };
                let page = Self::settings_page_for(entry, &plugin.pack.category);
                let item = PluginSettingEntry {
                    plugin_id: id.clone(),
                    id: entry_id.clone(),
                    key: format!("{id}:{entry_id}"),
                    label,
                    prompt,
                    kind,
                    checked,
                    value,
                    options,
                };
                if let Some((_, list)) = by_page.iter_mut().find(|(p, _)| *p == page) {
                    list.push(item);
                } else {
                    by_page.push((page, vec![item]));
                }
            }
            for (page, entries) in by_page {
                if entries.is_empty() {
                    continue;
                }
                let section = PluginSettingSection {
                    key: format!("{id}:{page:?}"),
                    plugin_id: id.clone(),
                    title: plugin.pack.name.clone(),
                    page,
                    entries,
                };
                sections.push((plugin.pack.priority, plugin.pack.name.clone(), section));
            }
        }
        sections.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.plugin_id.cmp(&b.2.plugin_id))
        });
        let next: Vec<PluginSettingSection> = sections.into_iter().map(|(_, _, s)| s).collect();
        if self.state.plugin_settings != next {
            self.state.plugin_settings = next;
        }
    }

    fn require_plugin_installed(&self, plugin_id: &str) -> Result<(), CommandError> {
        if self.plugins.find(plugin_id).is_some() {
            Ok(())
        } else {
            Err(CommandError::new(
                "unknown_plugin",
                format!("没有安装插件 {plugin_id}"),
            ))
        }
    }

    fn invoke_action(&mut self, id: &str, entry: &str) {
        if self.plugins.runtimes.contains_key(id) && self.plugins.find(id).is_some_and(|p| p.loaded)
        {
            let snapshot = self.plugin_snapshot(id);
            self.plugins.next_tag += 1;
            let tag = self.plugins.next_tag;
            self.plugins.invoke(
                id,
                "handleAction",
                Some(&json!(entry)),
                &snapshot,
                tag,
                Purpose::Action(tag),
            );
            // Polled once now, the evaluation wakes the engine when it finishes;
            // a command alone wakes nothing, and the answer would wait for
            // whatever woke the engine next.
            self.plugins_wake();
        } else if self.state.features.plugins && self.plugins.enabled(id) {
            self.plugins
                .pending_actions
                .push((id.to_string(), entry.to_string()));
            self.start_runtime(id);
        }
    }

    // ---- Commands ----

    pub(crate) fn install_plugin_command(&mut self, id: String) -> Result<(), CommandError> {
        let listing = self
            .plugins
            .listings
            .iter()
            .find(|listing| listing.pack.id == id)
            .cloned()
            .ok_or_else(|| CommandError::new("unknown_plugin", format!("市场里没有插件 {id}")))?;
        let missing = self
            .plugins
            .missing_installed_depends(&listing.pack.plugin_depends);
        if !missing.is_empty() {
            let reason = format!(
                "需要先安装前置插件 {}",
                self.plugins.format_depend_labels(&missing)
            );
            self.notify(Notice::PluginFailed {
                reason: reason.clone(),
            });
            return Err(CommandError::new("missing_plugin_depends", reason));
        }
        if self.plugins.busy.contains(&id) {
            return Ok(());
        }
        let installed_ids = self.plugins.installed_id_set();
        let known_names = self.plugins.known_plugin_names();
        self.plugins.busy.push(id.clone());
        in_background(&self.plugins.inbox, move || {
            let result = store::install_checked(&listing, &installed_ids, &known_names);
            vec![Done::Installed(id, result)]
        });
        self.show_plugins();
        Ok(())
    }

    pub(crate) fn import_plugin_command(
        &mut self,
        source: MediaSource,
    ) -> Result<(), CommandError> {
        let (path, cleanup_dir, display_name) = match bern::files::file_path(&source.url) {
            Some(path) => (path, None, None),
            None => {
                let (staged, temp_dir) = stage_plugin_source(&source.url)?;
                let name = bern::files::name(&source.url).filter(|n| !n.is_empty());
                (staged, Some(temp_dir), name)
            }
        };
        if let Ok(pack) = store::inspect_local_pack(&path) {
            let missing = self.plugins.missing_installed_depends(&pack.plugin_depends);
            if !missing.is_empty() {
                if let Some(dir) = cleanup_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                let reason = format!(
                    "需要先安装前置插件 {}",
                    self.plugins.format_depend_labels(&missing)
                );
                self.notify(Notice::PluginFailed {
                    reason: reason.clone(),
                });
                return Err(CommandError::new("missing_plugin_depends", reason));
            }
        }
        let id = display_name
            .or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let installed_ids = self.plugins.installed_id_set();
        let known_names = self.plugins.known_plugin_names();
        self.plugins.busy.push(id.clone());
        let inbox = Arc::clone(&self.plugins.inbox);
        in_background(&inbox, move || {
            let package = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case(store::PACKAGE_EXTENSION));
            let result = if path.is_dir() {
                store::import_folder_checked(&path, &installed_ids, &known_names)
            } else if package {
                store::import_package_checked(&path, &installed_ids, &known_names)
            } else {
                Err("请选择本地的 Erika 插件包（.epk）或插件文件夹".into())
            };
            if let Some(dir) = cleanup_dir {
                let _ = std::fs::remove_dir_all(dir);
            }
            vec![Done::Installed(id, result)]
        });
        Ok(())
    }

    pub(crate) fn open_plugin_info_command(&mut self, id: String) -> Result<(), CommandError> {
        let host = self.state.version.clone();
        let installed = self.plugins.find(&id);
        let listing = self
            .plugins
            .listings
            .iter()
            .find(|listing| listing.pack.id == id);
        let pack = installed
            .map(|plugin| &plugin.pack)
            .or(listing.map(|listing| &listing.pack))
            .ok_or_else(|| CommandError::new("unknown_plugin", format!("没有插件 {id}")))?;
        let plugin = self.plugin_row(pack, installed, listing, &host);
        let doc = PluginDocSource::of(&id, installed, listing);
        self.state.plugin_info = PluginInfo {
            open: true,
            loading: doc.is_some(),
            error: String::new(),
            blocks: if doc.is_some() {
                Vec::new()
            } else {
                markdown::paragraph(&plugin.description)
            },
            plugin: Some(plugin),
        };
        if let Some(doc) = doc {
            in_background(&self.plugins.inbox, move || {
                vec![Done::Readme(id, doc.blocks())]
            });
        }
        Ok(())
    }

    pub(crate) fn close_plugin_info_command(&mut self) -> Result<(), CommandError> {
        self.state.plugin_info = closed_info();
        Ok(())
    }

    /// Show the README that came, on the page still open for it; without
    /// one, what the market says of the plugin.
    fn readme_read(&mut self, id: &str, readme: Result<Vec<DocBlock>, String>) {
        let info = &mut self.state.plugin_info;
        let Some(plugin) = info
            .plugin
            .as_ref()
            .filter(|plugin| info.open && plugin.id == id)
        else {
            return;
        };
        let blocks = match readme {
            Ok(blocks) => blocks,
            Err(_) => Vec::new(),
        };
        info.blocks = if blocks.is_empty() {
            markdown::paragraph(&plugin.description)
        } else {
            blocks
        };
        info.loading = false;
    }

    pub(crate) fn uninstall_plugin_command(&mut self, id: String) -> Result<(), CommandError> {
        if self.plugins.find(&id).is_none() {
            return Err(CommandError::new(
                "unknown_plugin",
                format!("没有安装插件 {id}"),
            ));
        }
        let cascaded = self.disable_enabled_dependents(&id);
        self.stop_runtime(&id);
        store::remove(&id);
        self.plugins.installed.retain(|plugin| plugin.pack.id != id);
        let saved = &mut self.plugins.saved;
        saved.enabled.retain(|enabled| enabled != &id);
        saved.text.remove(&id);
        saved.switches.remove(&id);
        saved.storage.remove(&id);
        saved.save(&self.db);
        if self.plugins.cache.remove(&id).is_some() {
            save_plugin_cache(&self.db, &self.plugins.cache);
        }
        if !cascaded.is_empty() {
            self.notify(Notice::PluginDependentsDisabled {
                names: cascaded.join("、"),
            });
        }
        self.apply_extensions();
        self.rerun_plugin_danmaku();
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
        self.show_plugins();
        Ok(())
    }

    pub(crate) fn set_plugin_enabled_command(
        &mut self,
        id: String,
        enabled: bool,
    ) -> Result<(), CommandError> {
        let Some(pack) = self.plugins.find(&id).map(|plugin| plugin.pack.clone()) else {
            return Err(CommandError::new(
                "unknown_plugin",
                format!("没有安装插件 {id}"),
            ));
        };
        if enabled {
            let missing = self.plugins.missing_installed_depends(&pack.plugin_depends);
            if !missing.is_empty() {
                let reason = format!(
                    "需要先安装前置插件 {}",
                    self.plugins.format_depend_labels(&missing)
                );
                self.notify(Notice::OperationFailed {
                    reason: reason.clone(),
                });
                self.show_plugins();
                return Err(CommandError::new("missing_plugin_depends", reason));
            }
            let disabled = self
                .plugins
                .disabled_installed_depends(&pack.plugin_depends);
            if !disabled.is_empty() {
                let reason = format!(
                    "需要先启用前置插件 {}",
                    self.plugins.format_depend_labels(&disabled)
                );
                self.notify(Notice::OperationFailed {
                    reason: reason.clone(),
                });
                self.show_plugins();
                return Err(CommandError::new("disabled_plugin_depends", reason));
            }
            self.plugins.saved.enabled.retain(|on| on != &id);
            self.plugins.saved.enabled.push(id.clone());
            self.ensure_depend_show_switches(&id);
            self.start_runtime(&id);
        } else {
            let cascaded = self.disable_enabled_dependents(&id);
            self.plugins.saved.enabled.retain(|on| on != &id);
            self.stop_runtime(&id);
            // A plugin that unlocked the downloader takes it back with it.
            if pack.has("system.override") {
                self.plugins.saved.downloader = false;
                self.unlock_downloader(false);
            }
            if !cascaded.is_empty() {
                self.notify(Notice::PluginDependentsDisabled {
                    names: cascaded.join("、"),
                });
            }
        }
        self.plugins.saved.save(&self.db);
        self.apply_extensions();
        self.rerun_plugin_danmaku();
        self.refresh_enhancements();
        self.apply_enhancement();
        self.apply_filter();
        self.show_plugins();
        Ok(())
    }

    pub(crate) fn refresh_plugins_command(&mut self) -> Result<(), CommandError> {
        self.refresh_market();
        self.show_plugins();
        Ok(())
    }

    pub(crate) fn plugin_setting_toggle_command(
        &mut self,
        plugin_id: String,
        entry: String,
        checked: bool,
    ) -> Result<(), CommandError> {
        self.require_plugin_installed(&plugin_id)?;
        self.plugins
            .saved
            .switches
            .entry(plugin_id.clone())
            .or_default()
            .insert(entry.clone(), checked);
        self.plugins.saved.save(&self.db);
        self.show_plugin_settings();
        self.invoke_action(&plugin_id, &entry);
        Ok(())
    }

    pub(crate) fn plugin_setting_select_command(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.require_plugin_installed(&plugin_id)?;
        self.plugins
            .saved
            .text
            .entry(plugin_id.clone())
            .or_default()
            .insert(entry.clone(), value);
        self.plugins.saved.save(&self.db);
        self.show_plugin_settings();
        self.invoke_action(&plugin_id, &entry);
        Ok(())
    }

    pub(crate) fn plugin_setting_text_command(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.require_plugin_installed(&plugin_id)?;
        self.plugins
            .saved
            .text
            .entry(plugin_id.clone())
            .or_default()
            .insert(entry.clone(), value);
        self.plugins.saved.save(&self.db);
        self.state.plugin_settings_saved += 1;
        self.show_plugin_settings();
        self.invoke_action(&plugin_id, &entry);
        Ok(())
    }

    pub(crate) fn plugin_setting_action_command(
        &mut self,
        plugin_id: String,
        entry: String,
    ) -> Result<(), CommandError> {
        self.require_plugin_installed(&plugin_id)?;
        self.invoke_action(&plugin_id, &entry);
        Ok(())
    }

    pub(crate) fn dismiss_plugin_message_command(&mut self) -> Result<(), CommandError> {
        self.state.plugin_panel.has_message = false;
        Ok(())
    }
}

fn make_plugin_stage_dir() -> Result<PathBuf, CommandError> {
    static NEXT_STAGE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = NEXT_STAGE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "erika-plugin-import-{}-{millis}-{seq}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|e| CommandError::new("invalid_plugin", format!("无法创建临时目录：{e}")))?;
    Ok(dir)
}

fn safe_relative_path(raw: &str) -> Option<PathBuf> {
    let path = std::path::Path::new(raw);
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Normal(part) => clean.push(part),
            _ => return None,
        }
    }
    (!clean.as_os_str().is_empty()).then_some(clean)
}

fn stage_plugin_source(url: &str) -> Result<(PathBuf, PathBuf), CommandError> {
    let invalid = || {
        CommandError::new(
            "invalid_plugin",
            "请选择本地的 Erika 插件包（.epk）或插件文件夹",
        )
    };
    match bern::files::list(url) {
        Ok(top) => {
            if !top
                .iter()
                .any(|entry| !entry.folder && entry.name == "pack.json")
            {
                return Err(CommandError::new(
                    "invalid_plugin",
                    "文件夹里没有 pack.json",
                ));
            }
            let entries = bern::files::walk(url, |entry| !entry.name.starts_with('.'))
                .map_err(|e| CommandError::new("invalid_plugin", e.message))?;
            let stage_dir = make_plugin_stage_dir()?;
            for entry in entries {
                let Some(rel) = safe_relative_path(&entry.path) else {
                    let _ = std::fs::remove_dir_all(&stage_dir);
                    return Err(invalid());
                };
                let target = stage_dir.join(rel);
                if entry.folder {
                    if let Err(e) = std::fs::create_dir_all(&target) {
                        let _ = std::fs::remove_dir_all(&stage_dir);
                        return Err(CommandError::new("invalid_plugin", e.to_string()));
                    }
                    continue;
                }
                if let Some(parent) = target.parent()
                    && let Err(e) = std::fs::create_dir_all(parent)
                {
                    let _ = std::fs::remove_dir_all(&stage_dir);
                    return Err(CommandError::new("invalid_plugin", e.to_string()));
                }
                let bytes = match bern::files::read(&entry.url) {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(&stage_dir);
                        return Err(CommandError::new("invalid_plugin", e.message));
                    }
                };
                if let Err(e) = std::fs::write(&target, bytes) {
                    let _ = std::fs::remove_dir_all(&stage_dir);
                    return Err(CommandError::new("invalid_plugin", e.to_string()));
                }
            }
            Ok((stage_dir.clone(), stage_dir))
        }
        Err(err) if err.code == "not_a_folder" => {
            let name = bern::files::name(url).ok_or_else(invalid)?;
            let is_epk = std::path::Path::new(&name)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case(store::PACKAGE_EXTENSION));
            if !is_epk {
                return Err(invalid());
            }
            let file_name = std::path::Path::new(&name)
                .file_name()
                .ok_or_else(invalid)?;
            let bytes = bern::files::read(url)
                .map_err(|e| CommandError::new("invalid_plugin", e.message))?;
            let stage_dir = make_plugin_stage_dir()?;
            let target = stage_dir.join(file_name);
            if let Err(e) = std::fs::write(&target, bytes) {
                let _ = std::fs::remove_dir_all(&stage_dir);
                return Err(CommandError::new("invalid_plugin", e.to_string()));
            }
            Ok((target, stage_dir))
        }
        Err(_) => Err(invalid()),
    }
}

fn parse_danmaku_engine_entry(spec: &Value, default_name: &str) -> Option<DanmakuEngineEntry> {
    let obj = spec.as_object()?;
    let raw_id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let id = if raw_id.is_empty() {
        "default".to_string()
    } else {
        raw_id.to_string()
    };
    let raw_name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default();
    let name = if raw_name.is_empty() {
        default_name.to_string()
    } else {
        raw_name.to_string()
    };
    Some(DanmakuEngineEntry { id, name })
}

/// Wait for an evaluation on a worker thread.
#[cfg(feature = "bern-agent")]
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct Thread(std::thread::Thread);
    impl Wake for Thread {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Thread(std::thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut cx) {
            return output;
        }
        std::thread::park_timeout(std::time::Duration::from_millis(100));
    }
}

#[cfg(test)]
mod engine_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_state_round_trips() {
        let mut saved = Saved::default();
        saved.enabled.push("a".into());
        saved
            .text
            .entry("a".into())
            .or_default()
            .insert("key".into(), "值".into());
        saved
            .switches
            .entry("a".into())
            .or_default()
            .insert("on".into(), true);
        saved
            .storage
            .entry("a".into())
            .or_default()
            .insert("k".into(), "\"v\"".into());
        saved.downloader = true;
        assert_eq!(Saved::from_value(&saved.to_value()), saved);
        assert_eq!(Saved::from_value(&Value::Null), Saved::default());
    }

    #[test]
    fn stage_plugin_source_handles_epk_and_folder_urls() {
        struct MockPluginOpener;
        impl bern::files::Opener for MockPluginOpener {
            fn name(&self, url: &str) -> Option<String> {
                url.rsplit('/').next().map(str::to_string)
            }
            fn open(&self, url: &str) -> Result<bern::files::SourceFile, CommandError> {
                let bytes = match url {
                    "mock-content-plugin://doc/sample.epk" => b"PK-stub".to_vec(),
                    "mock-content-plugin://doc/notes.txt" => b"not-a-pack".to_vec(),
                    "mock-content-plugin://doc/pack.json" => br#"{"id":"demo"}"#.to_vec(),
                    "mock-content-plugin://doc/main.js" => b"export default {}".to_vec(),
                    _ => {
                        return Err(CommandError::new("source_unavailable", url.to_string()));
                    }
                };
                let len = bytes.len() as u64;
                Ok(bern::files::SourceFile::new(
                    std::io::Cursor::new(bytes),
                    len,
                ))
            }
            fn list(&self, url: &str) -> Result<Vec<bern::files::Entry>, CommandError> {
                match url {
                    "mock-content-plugin://tree/demo" => Ok(vec![
                        bern::files::Entry {
                            url: "mock-content-plugin://doc/pack.json".into(),
                            name: "pack.json".into(),
                            path: "pack.json".into(),
                            folder: false,
                            size: 13,
                            modified: None,
                        },
                        bern::files::Entry {
                            url: "mock-content-plugin://doc/sub".into(),
                            name: "sub".into(),
                            path: "sub".into(),
                            folder: true,
                            size: 0,
                            modified: None,
                        },
                    ]),
                    "mock-content-plugin://doc/sub" => Ok(vec![bern::files::Entry {
                        url: "mock-content-plugin://doc/main.js".into(),
                        name: "main.js".into(),
                        path: "main.js".into(),
                        folder: false,
                        size: 17,
                        modified: None,
                    }]),
                    "mock-content-plugin://tree/empty" => Ok(Vec::new()),
                    _ => Err(CommandError::new("not_a_folder", url.to_string())),
                }
            }
        }

        bern::files::install("mock-content-plugin", MockPluginOpener);

        // .epk file URI
        let (epk_path, epk_dir) =
            stage_plugin_source("mock-content-plugin://doc/sample.epk").expect("stage epk");
        assert_eq!(
            epk_path.file_name().and_then(|n| n.to_str()),
            Some("sample.epk")
        );
        assert_eq!(std::fs::read(&epk_path).unwrap(), b"PK-stub");
        let _ = std::fs::remove_dir_all(epk_dir);

        // non-.epk file URI is rejected
        assert_eq!(
            stage_plugin_source("mock-content-plugin://doc/notes.txt")
                .unwrap_err()
                .code,
            "invalid_plugin"
        );

        // plugin folder URI with pack.json + subfolder
        let (dir_path, dir_cleanup) =
            stage_plugin_source("mock-content-plugin://tree/demo").expect("stage folder");
        assert_eq!(
            std::fs::read(dir_path.join("pack.json")).unwrap(),
            br#"{"id":"demo"}"#
        );
        assert_eq!(
            std::fs::read(dir_path.join("sub/main.js")).unwrap(),
            b"export default {}"
        );
        let _ = std::fs::remove_dir_all(dir_cleanup);

        // folder without pack.json is rejected
        assert_eq!(
            stage_plugin_source("mock-content-plugin://tree/empty")
                .unwrap_err()
                .code,
            "invalid_plugin"
        );
    }
}
