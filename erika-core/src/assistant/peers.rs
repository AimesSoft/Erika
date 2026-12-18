//! Host bridge for LAN cross-device assistant interoperability (`bern::agent::peer`).
//!
//! Server metadata and remote peer entries (without tokens) are stored in
//! `erika-store`, while sensitive Bearer tokens stay in `settings::secrets`.
//! Mounting `PeerRegistry` on the local `Agent` is opt-in via `peer_set_enabled`.

use super::active::{cli_policy, permission};
use crate::ErikaEngine;
use crate::settings::secrets;
use bern::CommandError;
use bern::agent::{
    self, DEFAULT_PEER_PORT, PeerAuthMode, PeerConfig, PeerRegistry, generate_peer_token,
};
use erika_protocol::erika::{
    LanConfiguredPeer, LanDiscoveredPeer, LanPeerAuthMode, LanPeerPermissions, LanPeerUrl,
    LanPeersState, Notice,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
#[cfg(not(target_arch = "wasm32"))]
use std::{
    collections::VecDeque,
    sync::Condvar,
    time::{Duration, Instant},
};

const EXT_SERVER: &str = "agent.peers.server";
const EXT_PEERS: &str = "agent.peers.list";
const SECRET_SERVER_TOKEN: &str = "erika.agent.peer.server_token";
const SECRET_PEER_PREFIX: &str = "erika.agent.peer.token.";
#[cfg(not(target_arch = "wasm32"))]
const INBOUND_APPROVAL_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredServerConfig {
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_port")]
    port: u16,
    #[serde(default = "default_device_name")]
    device_name: String,
    #[serde(default = "default_auth_mode")]
    auth_mode: PeerAuthMode,
    #[serde(default = "default_true")]
    discoverable: bool,
    #[serde(default)]
    peer_id: String,
    #[serde(default)]
    user_configured: bool,
}

fn default_port() -> u16 {
    DEFAULT_PEER_PORT
}

fn default_true() -> bool {
    true
}

fn default_auth_mode() -> PeerAuthMode {
    PeerAuthMode::Open
}

fn default_device_name() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let host = gethostname::gethostname().to_string_lossy().trim().to_string();
        if !host.is_empty() {
            return format!("Erika ({host})");
        }
    }
    "Erika".to_string()
}

impl Default for StoredServerConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            port: DEFAULT_PEER_PORT,
            device_name: default_device_name(),
            auth_mode: PeerAuthMode::Open,
            discoverable: true,
            peer_id: String::new(),
            user_configured: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredPeerMeta {
    id: String,
    name: String,
    base_url: String,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default = "default_true")]
    allow_delegate: bool,
    #[serde(default = "default_true")]
    allow_cli: bool,
}

fn peer_token_secret_key(id: &str) -> String {
    format!("{SECRET_PEER_PREFIX}{id}")
}

fn parse_auth_mode(raw: &str) -> Result<PeerAuthMode, CommandError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "open" | "direct" => Ok(PeerAuthMode::Open),
        "" | "token_only" | "tokenonly" => Ok(PeerAuthMode::TokenOnly),
        "token_and_approval" | "tokenandapproval" | "approval" => {
            Ok(PeerAuthMode::TokenAndApproval)
        }
        "read_only" | "readonly" => Ok(PeerAuthMode::ReadOnly),
        other => Err(CommandError::new(
            "invalid_arguments",
            format!("不支持的授权模式「{other}」，仅支持 open / token_only / token_and_approval / read_only"),
        )),
    }
}

fn auth_mode_str(mode: PeerAuthMode) -> &'static str {
    match mode {
        PeerAuthMode::Open => "open",
        PeerAuthMode::TokenOnly => "token_only",
        PeerAuthMode::TokenAndApproval => "token_and_approval",
        PeerAuthMode::ReadOnly => "read_only",
    }
}

fn to_protocol_auth_mode(mode: PeerAuthMode) -> LanPeerAuthMode {
    match mode {
        PeerAuthMode::Open => LanPeerAuthMode::Open,
        PeerAuthMode::TokenOnly => LanPeerAuthMode::TokenOnly,
        PeerAuthMode::TokenAndApproval => LanPeerAuthMode::TokenAndApproval,
        PeerAuthMode::ReadOnly => LanPeerAuthMode::ReadOnly,
    }
}

fn from_protocol_auth_mode(mode: LanPeerAuthMode) -> PeerAuthMode {
    match mode {
        LanPeerAuthMode::Open => PeerAuthMode::Open,
        LanPeerAuthMode::TokenOnly => PeerAuthMode::TokenOnly,
        LanPeerAuthMode::TokenAndApproval => PeerAuthMode::TokenAndApproval,
        LanPeerAuthMode::ReadOnly => PeerAuthMode::ReadOnly,
    }
}

fn redact_token(token: &str) -> String {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        "••••".to_string()
    } else {
        let head: String = chars[..4].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}••••{tail}")
    }
}

fn normalize_url(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn lan_urls(port: u16) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if port == 0 {
            return Vec::new();
        }
        let mut urls: Vec<String> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .iter()
            .filter(|iface| !iface.is_loopback() && iface.ip().is_ipv4())
            .map(|iface| format!("http://{}:{port}", iface.ip()))
            .collect();
        urls.sort();
        urls.dedup();
        urls
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = port;
        Vec::new()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native_inbound {
    use super::*;
    use bern::agent::{
        Agent, AgentPeerTarget, InboundAuthorizer, InboundRequest, PeerAskReply, PeerAskRequest,
        PeerDeviceInfo, PeerServerConfig, PeerTarget, Session, Task,
    };
    use erika_protocol::erika::PeerAsking;

    struct PendingInbound {
        id: i64,
        asking: PeerAsking,
        decision: Option<bool>,
    }

    #[derive(Default)]
    struct QueueState {
        next_id: i64,
        queue: VecDeque<PendingInbound>,
    }

    pub(super) struct InboundApprovalQueue {
        state: Mutex<QueueState>,
        cv: Condvar,
        waker: Mutex<Option<bern::wake::Waker>>,
    }

    impl Default for InboundApprovalQueue {
        fn default() -> Self {
            Self {
                state: Mutex::new(QueueState::default()),
                cv: Condvar::new(),
                waker: Mutex::new(None),
            }
        }
    }

    impl InboundApprovalQueue {
        pub(super) fn set_waker(&self, waker: Option<bern::wake::Waker>) {
            *self.waker.lock().unwrap_or_else(|e| e.into_inner()) = waker;
        }

        fn wake(&self) {
            if let Some(waker) = self.waker.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                waker.wake();
            }
        }

        pub(super) fn current_asking(&self) -> Option<PeerAsking> {
            self.state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .queue
                .iter()
                .find(|item| item.decision.is_none())
                .map(|item| item.asking.clone())
        }

        pub(super) fn decide(&self, allow: bool) -> bool {
            let decided = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(item) = state.queue.iter_mut().find(|item| item.decision.is_none()) {
                    item.decision = Some(allow);
                    true
                } else {
                    false
                }
            };
            if decided {
                self.cv.notify_all();
                self.wake();
            }
            decided
        }

        pub(super) fn cancel_all(&self) {
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                for item in &mut state.queue {
                    if item.decision.is_none() {
                        item.decision = Some(false);
                    }
                }
            }
            self.cv.notify_all();
            self.wake();
        }
    }

    fn preview(text: &str, max: usize) -> String {
        let trimmed = text.trim();
        let mut chars = trimmed.chars();
        let out: String = chars.by_ref().take(max).collect();
        if chars.next().is_some() {
            format!("{out}…")
        } else {
            out
        }
    }

    impl InboundAuthorizer for InboundApprovalQueue {
        fn authorize(&self, request: &InboundRequest) -> bool {
            let (remote_addr, kind, summary) = match request {
                InboundRequest::Ask {
                    remote_addr,
                    prompt,
                    ..
                } => (
                    remote_addr.clone(),
                    "ask".to_string(),
                    format!("远程助手对话：{}", preview(prompt, 160)),
                ),
                InboundRequest::Cli {
                    remote_addr,
                    target,
                    params,
                    ..
                } => (
                    remote_addr.clone(),
                    "cli".to_string(),
                    format!(
                        "远程执行命令 {}（{}）",
                        target,
                        preview(&params.to_string(), 120)
                    ),
                ),
            };
            let id = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                state.next_id += 1;
                let id = state.next_id;
                state.queue.push_back(PendingInbound {
                    id,
                    asking: PeerAsking {
                        id,
                        remote_addr,
                        kind,
                        summary,
                    },
                    decision: None,
                });
                id
            };
            self.wake();

            let deadline = Instant::now() + INBOUND_APPROVAL_TIMEOUT;
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let allowed = loop {
                if let Some(decision) = state
                    .queue
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| item.decision)
                {
                    break decision;
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break false;
                }
                let (guard, timeout) = self
                    .cv
                    .wait_timeout(state, remaining)
                    .unwrap_or_else(|e| e.into_inner());
                state = guard;
                if timeout.timed_out() {
                    let decision = state
                        .queue
                        .iter()
                        .find(|item| item.id == id)
                        .and_then(|item| item.decision);
                    break decision.unwrap_or(false);
                }
            };
            state.queue.retain(|item| item.id != id);
            drop(state);
            self.wake();
            allowed
        }
    }

    /// Erika's `PeerTarget` wrapper: reuses `AgentPeerTarget` with Erika's full
    /// `cli_policy()`, `permission()`, skills, and live plugin AI tools context,
    /// while deliberately NOT re-attaching `.with_peers(...)` to avoid A->B->A loops.
    pub(super) struct ErikaPeerTarget {
        inner: AgentPeerTarget,
        plugin_tools_hint: Arc<RwLock<String>>,
    }

    impl ErikaPeerTarget {
        pub(super) fn new(peer_id: String, plugin_tools_hint: Arc<RwLock<String>>) -> Self {
            let inner = AgentPeerTarget::new(|| {
                let mut agent = agent::current()?.with_deepseek_web_api();
                if let Ok(skills) = agent::Skills::application() {
                    agent = agent.with_automatic_skill_learning(Arc::new(skills));
                }
                // Never mount `.with_peers(...)` on inbound remote agents to prevent A -> B -> A cycles.
                Ok(agent.with_permissions(cli_policy(), permission))
            })
            .with_peer_id(peer_id);
            Self {
                inner,
                plugin_tools_hint,
            }
        }
    }

    impl PeerTarget for ErikaPeerTarget {
        fn device_info(&self, config: &PeerServerConfig) -> PeerDeviceInfo {
            self.inner.device_info(config)
        }

        fn make_agent(&self) -> agent::Result<Agent> {
            self.inner.make_agent()
        }

        fn ask(
            &self,
            mut req: PeerAskRequest,
            session: Session,
            session_id: String,
            config: &PeerServerConfig,
            cancel: agent::Cancel,
        ) -> Task<'_, agent::Result<PeerAskReply>> {
            let tools_hint = self
                .plugin_tools_hint
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if !tools_hint.is_empty() {
                req.context = Some(match req.context {
                    Some(existing) if !existing.trim().is_empty() => {
                        format!("{existing}\n\n{tools_hint}")
                    }
                    _ => tools_hint,
                });
            }
            self.inner.ask(req, session, session_id, config, cancel)
        }
    }
}

enum PeerBgDone {
    #[cfg(not(target_arch = "wasm32"))]
    Scanned(Vec<agent::DiscoveredPeer>),
    Probed {
        id: String,
        name: String,
        result: Result<String, String>,
    },
}

pub(crate) struct PeerHost {
    pub(crate) registry: Arc<PeerRegistry>,
    pub(crate) bridge_enabled: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) server: Arc<Mutex<Option<(agent::PeerServer, Option<agent::PeerBeacon>)>>>,
    config: StoredServerConfig,
    server_token: String,
    discovered: Vec<agent::DiscoveredPeer>,
    peer_statuses: HashMap<String, String>,
    scanning: bool,
    status: String,
    last_error: String,
    saved_revision: i64,
    bg_inbox: Arc<Mutex<Vec<PeerBgDone>>>,
    #[cfg(not(target_arch = "wasm32"))]
    inbound: Arc<native_inbound::InboundApprovalQueue>,
    plugin_tools_hint: Arc<RwLock<String>>,
    loaded: bool,
}

impl Default for PeerHost {
    fn default() -> Self {
        Self {
            registry: Arc::new(PeerRegistry::new()),
            bridge_enabled: Arc::new(AtomicBool::new(false)),
            #[cfg(not(target_arch = "wasm32"))]
            server: Arc::new(Mutex::new(None)),
            config: StoredServerConfig::default(),
            server_token: String::new(),
            discovered: Vec::new(),
            peer_statuses: HashMap::new(),
            scanning: false,
            status: String::new(),
            last_error: String::new(),
            saved_revision: 0,
            bg_inbox: Arc::new(Mutex::new(Vec::new())),
            #[cfg(not(target_arch = "wasm32"))]
            inbound: Arc::new(native_inbound::InboundApprovalQueue::default()),
            plugin_tools_hint: Arc::new(RwLock::new(String::new())),
            loaded: false,
        }
    }
}

impl Drop for PeerHost {
    fn drop(&mut self) {
        self.stop_server();
    }
}

impl PeerHost {
    pub(crate) fn is_bridge_enabled(&self) -> bool {
        self.bridge_enabled.load(Ordering::SeqCst)
    }

    pub(crate) fn set_plugin_tools_hint(&self, hint: String) {
        *self
            .plugin_tools_hint
            .write()
            .unwrap_or_else(|e| e.into_inner()) = hint;
    }

    fn stop_server(&self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.inbound.cancel_all();
            let running = self
                .server
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
            if let Some((server, beacon)) = running {
                if let Some(beacon) = beacon {
                    beacon.stop();
                }
                server.stop();
            }
        }
    }

    fn ensure_loaded(&mut self, db: &erika_store::Db) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        let mut need_persist = false;
        if let Some(raw) = db.extension(EXT_SERVER)
            && let Ok(mut cfg) = serde_json::from_str::<StoredServerConfig>(&raw)
        {
            // Smoothly upgrade old v1 default (disabled + TokenOnly written automatically)
            // to direct LAN Open + auto-discover without overwriting explicit user choices.
            if !cfg.user_configured && !cfg.enabled && cfg.auth_mode == PeerAuthMode::TokenOnly {
                cfg.enabled = true;
                cfg.auth_mode = PeerAuthMode::Open;
                cfg.discoverable = true;
                need_persist = true;
            }
            self.config = cfg;
        }
        if self.config.peer_id.trim().is_empty() {
            self.config.peer_id = format!("erika-{}", &generate_peer_token()[..16]);
            need_persist = true;
        }
        if self.config.device_name.trim().is_empty() {
            self.config.device_name = default_device_name();
        }
        if need_persist {
            self.persist_server(db);
        }
        self.registry
            .set_local_peer_id(self.config.peer_id.clone());
        if let Ok(Some(token)) = secrets::read(SECRET_SERVER_TOKEN)
            && !token.trim().is_empty()
        {
            self.server_token = token;
        }
        if let Some(raw) = db.extension(EXT_PEERS)
            && let Ok(list) = serde_json::from_str::<Vec<StoredPeerMeta>>(&raw)
        {
            for meta in list {
                let token = secrets::read(&peer_token_secret_key(&meta.id))
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                self.registry.upsert(PeerConfig {
                    id: meta.id,
                    name: meta.name,
                    base_url: meta.base_url,
                    token,
                    enabled: meta.enabled,
                    allow_delegate: meta.allow_delegate,
                    allow_cli: meta.allow_cli,
                });
            }
        }
    }

    fn persist_server(&self, db: &erika_store::Db) {
        if let Ok(raw) = serde_json::to_string(&self.config) {
            db.set_extension(EXT_SERVER, Some(&raw));
        }
    }

    fn persist_peers(&self, db: &erika_store::Db) {
        let metas: Vec<StoredPeerMeta> = self
            .registry
            .list()
            .into_iter()
            .map(|peer| StoredPeerMeta {
                id: peer.id,
                name: peer.name,
                base_url: peer.base_url,
                enabled: peer.enabled,
                allow_delegate: peer.allow_delegate,
                allow_cli: peer.allow_cli,
            })
            .collect();
        if let Ok(raw) = serde_json::to_string(&metas) {
            db.set_extension(EXT_PEERS, Some(&raw));
        }
    }

    fn ensure_token(&mut self) -> Result<String, CommandError> {
        if self.server_token.trim().is_empty() {
            let fresh = generate_peer_token();
            secrets::write(SECRET_SERVER_TOKEN, &fresh)?;
            self.server_token = fresh;
        }
        Ok(self.server_token.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn build_server_config(&self) -> agent::PeerServerConfig {
        agent::PeerServerConfig {
            bind_addr: "0.0.0.0".into(),
            port: self.config.port,
            device_name: self.config.device_name.clone(),
            auth_token: self.server_token.clone(),
            auth_mode: self.config.auth_mode,
            allow_delegate: true,
            allow_cli: true,
            cli_policy: cli_policy(),
            max_sessions: 16,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn apply_server(&mut self) -> Result<(), CommandError> {
        self.inbound.set_waker(bern::wake::waker());
        self.last_error.clear();
        self.registry
            .set_local_peer_id(self.config.peer_id.clone());
        self.registry
            .set_auto_discover(self.is_bridge_enabled() && self.config.discoverable);
        if !self.config.enabled {
            self.stop_server();
            return Ok(());
        }
        if self.config.auth_mode == PeerAuthMode::TokenOnly {
            let _ = self.ensure_token()?;
        }
        let desired = self.build_server_config();
        let mut guard = self.server.lock().unwrap_or_else(|e| e.into_inner());
        let same_port = guard.as_ref().is_some_and(|(server, _)| {
            desired.port != 0 && server.local_addr().port() == desired.port
        });
        if same_port {
            if let Some((server, beacon)) = guard.as_mut() {
                server.update_config(desired);
                if self.config.discoverable {
                    if beacon.is_none() {
                        match agent::PeerBeacon::start_for_server(
                            agent::DEFAULT_DISCOVERY_PORT,
                            server,
                        ) {
                            Ok(started) => *beacon = Some(started),
                            Err(err) => {
                                self.last_error = format!("UDP 发现广播未启动：{}", err.message);
                            }
                        }
                    }
                } else if let Some(old) = beacon.take() {
                    old.stop();
                }
            }
            return Ok(());
        }
        // Port changed or server not running yet: restart cleanly.
        if let Some((old_server, old_beacon)) = guard.take() {
            if let Some(old_beacon) = old_beacon {
                old_beacon.stop();
            }
            old_server.stop();
        }
        let target = Arc::new(native_inbound::ErikaPeerTarget::new(
            self.config.peer_id.clone(),
            Arc::clone(&self.plugin_tools_hint),
        ));
        let authorizer: Arc<dyn agent::InboundAuthorizer> = self.inbound.clone();
        let server =
            agent::PeerServer::start_with_authorizer(desired, target, Some(authorizer)).map_err(
                |err| {
                    self.last_error = err.message.clone();
                    CommandError::new(err.code, err.message)
                },
            )?;
        let beacon = if self.config.discoverable {
            match agent::PeerBeacon::start_for_server(agent::DEFAULT_DISCOVERY_PORT, &server) {
                Ok(started) => Some(started),
                Err(err) => {
                    self.last_error = format!("UDP 发现广播未启动：{}", err.message);
                    None
                }
            }
        } else {
            None
        };
        *guard = Some((server, beacon));
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    fn apply_server(&mut self) -> Result<(), CommandError> {
        if self.config.enabled {
            return Err(CommandError::new(
                "platform_unavailable",
                "网页版暂不支持开启本机局域网助手服务",
            ));
        }
        Ok(())
    }

    fn ui_state(&self) -> LanPeersState {
        let active = self.is_bridge_enabled();
        #[cfg(not(target_arch = "wasm32"))]
        let (server_running, bound_port) = {
            let guard = self.server.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_ref() {
                Some((server, _)) => (true, server.local_addr().port()),
                None => (false, self.config.port),
            }
        };
        #[cfg(target_arch = "wasm32")]
        let (server_running, bound_port) = (false, self.config.port);

        let manual = self.registry.list();
        let manual_ids: std::collections::HashSet<&str> =
            manual.iter().map(|p| p.id.as_str()).collect();
        let manual_urls: std::collections::HashSet<String> = manual
            .iter()
            .map(|p| normalize_url(&p.base_url))
            .filter(|u| !u.is_empty())
            .collect();

        let discovered = self
            .discovered
            .iter()
            .filter(|item| item.peer_id != self.config.peer_id)
            .map(|item| {
                let norm = normalize_url(&item.base_url);
                let paired =
                    manual_ids.contains(item.peer_id.as_str()) || manual_urls.contains(&norm);
                LanDiscoveredPeer {
                    peer_id: item.peer_id.clone(),
                    name: if item.device_name.trim().is_empty() {
                        item.peer_id.clone()
                    } else {
                        item.device_name.clone()
                    },
                    base_url: item.base_url.clone(),
                    requires_token: item.requires_token,
                    paired,
                }
            })
            .collect();

        let peers = manual
            .iter()
            .map(|peer| LanConfiguredPeer {
                id: peer.id.clone(),
                name: peer.name.clone(),
                base_url: peer.base_url.clone(),
                allow_delegate: peer.allow_delegate,
                allow_cli: peer.allow_cli,
                status_text: self
                    .peer_statuses
                    .get(&peer.id)
                    .cloned()
                    .unwrap_or_default(),
            })
            .collect();

        let urls = if server_running {
            lan_urls(bound_port)
                .into_iter()
                .map(|url| LanPeerUrl { url })
                .collect()
        } else {
            Vec::new()
        };

        LanPeersState {
            active,
            server_enabled: self.config.enabled,
            server_running,
            discoverable: self.config.discoverable,
            device_name: self.config.device_name.clone(),
            port: i64::from(self.config.port),
            auth_mode: to_protocol_auth_mode(self.config.auth_mode),
            has_token: !self.server_token.trim().is_empty(),
            token_preview: redact_token(&self.server_token),
            lan_urls: urls,
            discovered,
            peers,
            scanning: self.scanning,
            status: self.status.clone(),
            error: self.last_error.clone(),
            saved_revision: self.saved_revision,
        }
    }

    fn status_value(&self) -> Value {
        #[cfg(not(target_arch = "wasm32"))]
        let (server_running, bound_port, beacon_running) = {
            let guard = self.server.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_ref() {
                Some((server, beacon)) => (true, server.local_addr().port(), beacon.is_some()),
                None => (false, self.config.port, false),
            }
        };
        #[cfg(target_arch = "wasm32")]
        let (server_running, bound_port, beacon_running) = (false, self.config.port, false);

        json!({
            "bridge_enabled": self.is_bridge_enabled(),
            "server_enabled": self.config.enabled,
            "server_running": server_running,
            "peer_id": self.config.peer_id,
            "port": self.config.port,
            "bound_port": bound_port,
            "device_name": self.config.device_name,
            "auth_mode": auth_mode_str(self.config.auth_mode),
            "discoverable": self.config.discoverable,
            "beacon_running": beacon_running,
            "has_token": !self.server_token.trim().is_empty(),
            "lan_urls": if server_running { lan_urls(bound_port) } else { Vec::new() },
            "peers": self.registry.public_list(),
            "error": self.last_error,
        })
    }
}

impl ErikaEngine {
    pub(crate) fn sync_lan_peers_state(&mut self) {
        self.peers.ensure_loaded(&self.db);
        let next = self.peers.ui_state();
        if self.state.lan_peers != next {
            self.state.lan_peers = next;
        }
    }

    pub(crate) fn peers_wake(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.peers.inbound.set_waker(bern::wake::waker());
            self.state.peer_asking = self.peers.inbound.current_asking();
        }
        let done: Vec<PeerBgDone> = std::mem::take(
            &mut *self
                .peers
                .bg_inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        if done.is_empty() {
            return;
        }
        for item in done {
            match item {
                #[cfg(not(target_arch = "wasm32"))]
                PeerBgDone::Scanned(found) => {
                    self.peers.scanning = false;
                    self.peers.registry.sync_discovered(found.clone());
                    let count = found.len();
                    self.peers.discovered = found;
                    self.peers.status = if count == 0 {
                        "未发现同网段设备".to_string()
                    } else {
                        format!("发现 {count} 台同网段设备")
                    };
                }
                PeerBgDone::Probed { id, name, result } => match result {
                    Ok(summary) => {
                        self.peers.peer_statuses.insert(id, summary);
                        self.peers.last_error.clear();
                        self.peers.status = format!("{name} 已连接");
                    }
                    Err(err) => {
                        self.peers
                            .peer_statuses
                            .insert(id, format!("连接失败：{err}"));
                        self.peers.last_error = format!("{name}：{err}");
                    }
                },
            }
        }
        self.sync_lan_peers_state();
    }

    pub(crate) fn peer_set_enabled_command(
        &mut self,
        enabled: bool,
    ) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        self.peers.bridge_enabled.store(enabled, Ordering::SeqCst);
        self.peers
            .registry
            .set_local_peer_id(self.peers.config.peer_id.clone());
        if !enabled {
            self.peers.stop_server();
            self.peers.registry.set_auto_discover(false);
            self.state.peer_asking = None;
        } else {
            self.peers
                .registry
                .set_auto_discover(self.peers.config.discoverable);
            if self.peers.config.enabled {
                // Best-effort start of saved server when bridge turns on; keep error in status.
                let _ = self.peers.apply_server();
            }
        }
        self.sync_lan_peers_state();
        Ok(self.peers.status_value().to_string())
    }

    pub(crate) fn peer_status_command(&mut self) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        Ok(self.peers.status_value().to_string())
    }

    pub(crate) fn peer_configure_server_command(
        &mut self,
        enabled: bool,
        port: i64,
        device_name: String,
        auth_token: String,
        auth_mode: String,
        discoverable: bool,
    ) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let port = u16::try_from(port).map_err(|_| {
            CommandError::new("invalid_arguments", "端口必须在 0 到 65535 之间")
        })?;
        let mode = parse_auth_mode(&auth_mode)?;
        let trimmed_name = device_name.trim();
        let name = if trimmed_name.is_empty() {
            default_device_name()
        } else {
            trimmed_name.to_string()
        };
        let trimmed_token = auth_token.trim();
        if !trimmed_token.is_empty() {
            secrets::write(SECRET_SERVER_TOKEN, trimmed_token)?;
            self.peers.server_token = trimmed_token.to_string();
        } else if enabled && mode == PeerAuthMode::TokenOnly {
            let _ = self.peers.ensure_token()?;
        }
        self.peers.config.enabled = enabled;
        self.peers.config.port = port;
        self.peers.config.device_name = name;
        self.peers.config.auth_mode = mode;
        self.peers.config.discoverable = discoverable;
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        if enabled {
            self.peers.bridge_enabled.store(true, Ordering::SeqCst);
        }
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result?;
        Ok(self.peers.status_value().to_string())
    }

    pub(crate) fn peer_reveal_token_command(&mut self) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let token = self.peers.ensure_token()?;
        self.sync_lan_peers_state();
        Ok(json!({ "token": token }).to_string())
    }

    pub(crate) fn peer_regenerate_token_command(&mut self) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let fresh = generate_peer_token();
        secrets::write(SECRET_SERVER_TOKEN, &fresh)?;
        self.peers.server_token = fresh.clone();
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let desired = self.peers.build_server_config();
            if let Some((server, _)) = self
                .peers
                .server
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                server.update_config(desired);
            }
        }
        self.sync_lan_peers_state();
        Ok(json!({ "token": fresh }).to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn peer_upsert_command(
        &mut self,
        id: String,
        name: String,
        base_url: String,
        token: String,
        enabled: bool,
        allow_delegate: bool,
        allow_cli: bool,
    ) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let name = name.trim().to_string();
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if name.is_empty() {
            return Err(CommandError::new("invalid_arguments", "设备名称不能为空"));
        }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(CommandError::new(
                "invalid_arguments",
                "设备地址必须以 http:// 或 https:// 开头",
            ));
        }
        let id = {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                format!("peer-{}", &generate_peer_token()[..12])
            } else {
                trimmed.to_string()
            }
        };
        let existing_token = self
            .peers
            .registry
            .list()
            .into_iter()
            .find(|p| p.id == id)
            .map(|p| p.token)
            .unwrap_or_default();
        let trimmed_token = token.trim();
        let final_token = if !trimmed_token.is_empty() {
            secrets::write(&peer_token_secret_key(&id), trimmed_token)?;
            trimmed_token.to_string()
        } else {
            existing_token
        };
        let peer = PeerConfig {
            id,
            name,
            base_url,
            token: final_token,
            enabled,
            allow_delegate,
            allow_cli,
        };
        let info = peer.public_info();
        self.peers.registry.upsert(peer);
        self.peers.persist_peers(&self.db);
        self.sync_lan_peers_state();
        Ok(json!({
            "peer": info,
            "peers": self.peers.registry.public_list(),
        })
        .to_string())
    }

    pub(crate) fn peer_remove_command(&mut self, id: String) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let id = id.trim().to_string();
        let removed = self.peers.registry.remove(&id);
        let _ = secrets::delete(&peer_token_secret_key(&id));
        self.peers.peer_statuses.remove(&id);
        self.peers.persist_peers(&self.db);
        self.sync_lan_peers_state();
        Ok(json!({
            "removed": removed,
            "peers": self.peers.registry.public_list(),
        })
        .to_string())
    }

    pub(crate) fn peer_discover_command(&mut self, timeout_ms: i64) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        #[cfg(target_arch = "wasm32")]
        {
            let _ = timeout_ms;
            return Err(CommandError::new(
                "platform_unavailable",
                "网页版暂不支持局域网 UDP 发现",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let ms = if timeout_ms <= 0 {
                1500u64
            } else {
                (timeout_ms as u64).clamp(100, 10_000)
            };
            let self_peer_id = self.peers.config.peer_id.clone();
            let discovered: Vec<agent::DiscoveredPeer> = agent::discover_lan_peers(ms)
                .into_iter()
                .filter(|peer| peer.peer_id != self_peer_id)
                .collect();
            self.peers.registry.sync_discovered(discovered.clone());
            self.peers.discovered = discovered.clone();
            self.sync_lan_peers_state();
            Ok(json!({ "peers": discovered }).to_string())
        }
    }

    pub(crate) fn peer_probe_command(&mut self, id: String) -> Result<String, CommandError> {
        self.peers.ensure_loaded(&self.db);
        let needle = id.trim();
        let peer = self
            .peers
            .registry
            .list()
            .into_iter()
            .find(|p| p.id == needle || p.name.eq_ignore_ascii_case(needle))
            .ok_or_else(|| {
                CommandError::new("unknown_peer", format!("未找到局域网节点：{needle}"))
            })?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = peer;
            return Err(CommandError::new(
                "platform_unavailable",
                "网页版暂不支持同步探测远端节点",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let cancel = agent::Cancel::new();
            match crate::plugins::block_on(agent::probe_peer(&peer, cancel)) {
                Ok(info) => Ok(json!({
                    "ok": true,
                    "peer": peer.public_info(),
                    "info": info,
                })
                .to_string()),
                Err(err) => Ok(json!({
                    "ok": false,
                    "peer": peer.public_info(),
                    "error": {
                        "code": err.code,
                        "message": err.message,
                    }
                })
                .to_string()),
            }
        }
    }

    pub(crate) fn peer_decide_inbound_command(&mut self, allow: bool) -> Result<(), CommandError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.peers.inbound.decide(allow);
            self.state.peer_asking = self.peers.inbound.current_asking();
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = allow;
            self.state.peer_asking = None;
        }
        Ok(())
    }

    // ---- Native UI commands (`Settings › LAN and Remote`) ----

    pub(crate) fn lan_peer_set_enabled_command(
        &mut self,
        enabled: bool,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        self.peers.config.enabled = enabled;
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result
    }

    pub(crate) fn lan_peer_set_discoverable_command(
        &mut self,
        discoverable: bool,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        self.peers.config.discoverable = discoverable;
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result
    }

    pub(crate) fn lan_peer_set_auth_mode_command(
        &mut self,
        mode: LanPeerAuthMode,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        self.peers.config.auth_mode = from_protocol_auth_mode(mode);
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result
    }

    pub(crate) fn lan_peer_set_device_name_command(
        &mut self,
        name: String,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        let trimmed = name.trim();
        self.peers.config.device_name = if trimmed.is_empty() {
            default_device_name()
        } else {
            trimmed.to_string()
        };
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result
    }

    pub(crate) fn lan_peer_set_port_command(&mut self, port: String) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        let parsed: i64 = port.trim().parse().unwrap_or(0);
        if !(1..=65535).contains(&parsed) {
            self.peers.last_error = "端口须在 1 到 65535 之间".to_string();
            self.sync_lan_peers_state();
            return Err(CommandError::new(
                "invalid_port",
                "端口须在 1 到 65535 之间",
            ));
        }
        self.peers.config.port = parsed as u16;
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        let result = self.peers.apply_server();
        self.sync_lan_peers_state();
        result
    }

    pub(crate) fn lan_peer_set_custom_token_command(
        &mut self,
        token: String,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        let trimmed = token.trim();
        if trimmed.is_empty() {
            let _ = secrets::delete(SECRET_SERVER_TOKEN);
            self.peers.server_token.clear();
        } else {
            secrets::write(SECRET_SERVER_TOKEN, trimmed)?;
            self.peers.server_token = trimmed.to_string();
        }
        self.peers.config.user_configured = true;
        self.peers.persist_server(&self.db);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let desired = self.peers.build_server_config();
            if let Some((server, _)) = self
                .peers
                .server
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
            {
                server.update_config(desired);
            }
        }
        self.peers.last_error.clear();
        self.sync_lan_peers_state();
        Ok(())
    }

    pub(crate) fn lan_peer_copy_url_command(&mut self, url: String) -> Result<(), CommandError> {
        bern::platform::copy_text(url.trim())?;
        self.notify(Notice::LanPeerUrlCopied);
        Ok(())
    }

    pub(crate) fn lan_peer_copy_token_command(&mut self) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        if self.peers.server_token.trim().is_empty() {
            return Err(CommandError::new("no_token", "尚未设置访问密钥"));
        }
        bern::platform::copy_text(&self.peers.server_token)?;
        self.notify(Notice::LanPeerTokenCopied);
        Ok(())
    }

    pub(crate) fn lan_peer_regenerate_token_command(&mut self) -> Result<(), CommandError> {
        let _ = self.peer_regenerate_token_command()?;
        self.notify(Notice::LanPeerTokenRegenerated);
        Ok(())
    }

    pub(crate) fn lan_peer_scan_command(&mut self) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        #[cfg(target_arch = "wasm32")]
        {
            self.peers.last_error = "网页版暂不支持局域网 UDP 发现".to_string();
            self.sync_lan_peers_state();
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if self.peers.scanning {
                return Ok(());
            }
            self.peers.scanning = true;
            self.peers.status.clear();
            self.peers.last_error.clear();
            self.sync_lan_peers_state();
            let self_peer_id = self.peers.config.peer_id.clone();
            let inbox = Arc::downgrade(&self.peers.bg_inbox);
            let waker = bern::wake::waker();
            let _ = std::thread::Builder::new()
                .name("erika-lan-peer-scan".into())
                .spawn(move || {
                    let found: Vec<agent::DiscoveredPeer> = agent::discover_lan_peers(1500)
                        .into_iter()
                        .filter(|peer| peer.peer_id != self_peer_id)
                        .collect();
                    if let Some(inbox) = inbox.upgrade() {
                        inbox
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(PeerBgDone::Scanned(found));
                        if let Some(waker) = waker {
                            waker.wake();
                        }
                    }
                });
            Ok(())
        }
    }

    fn spawn_peer_probe(&mut self, peer: PeerConfig) {
        self.peers
            .peer_statuses
            .insert(peer.id.clone(), "正在测试…".to_string());
        self.sync_lan_peers_state();
        #[cfg(target_arch = "wasm32")]
        {
            let _ = peer;
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let inbox = Arc::downgrade(&self.peers.bg_inbox);
            let waker = bern::wake::waker();
            let _ = std::thread::Builder::new()
                .name("erika-lan-peer-probe".into())
                .spawn(move || {
                    let cancel = agent::Cancel::new();
                    let result = match crate::plugins::block_on(agent::probe_peer(&peer, cancel)) {
                        Ok(info) => {
                            let label = match info.auth_mode {
                                PeerAuthMode::ReadOnly => "在线 · 只读",
                                _ => "在线",
                            };
                            Ok(label.to_string())
                        }
                        Err(err) => Err(err.message),
                    };
                    if let Some(inbox) = inbox.upgrade() {
                        inbox
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .push(PeerBgDone::Probed {
                                id: peer.id,
                                name: peer.name,
                                result,
                            });
                        if let Some(waker) = waker {
                            waker.wake();
                        }
                    }
                });
        }
    }

    pub(crate) fn lan_peer_upsert_command(
        &mut self,
        name: String,
        base_url: String,
        token: String,
        permissions: LanPeerPermissions,
    ) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        let name = name.trim().to_string();
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if name.is_empty() {
            self.peers.last_error = "设备名称不能为空".to_string();
            self.sync_lan_peers_state();
            return Err(CommandError::new("invalid_arguments", "设备名称不能为空"));
        }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            self.peers.last_error = "设备地址必须以 http:// 或 https:// 开头".to_string();
            self.sync_lan_peers_state();
            return Err(CommandError::new(
                "invalid_arguments",
                "设备地址必须以 http:// 或 https:// 开头",
            ));
        }
        let norm = normalize_url(&base_url);
        let existing_id = self
            .peers
            .registry
            .list()
            .into_iter()
            .find(|p| normalize_url(&p.base_url) == norm || p.name.eq_ignore_ascii_case(&name))
            .map(|p| p.id);
        let id = existing_id
            .unwrap_or_else(|| format!("peer-{}", &generate_peer_token()[..12]));
        let trimmed_token = token.trim();
        let final_token = if trimmed_token.is_empty() {
            let _ = secrets::delete(&peer_token_secret_key(&id));
            String::new()
        } else {
            secrets::write(&peer_token_secret_key(&id), trimmed_token)?;
            trimmed_token.to_string()
        };
        let (allow_delegate, allow_cli) = match permissions {
            LanPeerPermissions::Full => (true, true),
            LanPeerPermissions::DelegateOnly => (true, false),
            LanPeerPermissions::CliOnly => (false, true),
        };
        let peer = PeerConfig {
            id: id.clone(),
            name,
            base_url,
            token: final_token,
            enabled: true,
            allow_delegate,
            allow_cli,
        };
        self.peers.registry.upsert(peer.clone());
        self.peers.persist_peers(&self.db);
        self.peers.last_error.clear();
        self.peers.status.clear();
        self.peers.saved_revision += 1;
        self.spawn_peer_probe(peer);
        Ok(())
    }

    pub(crate) fn lan_peer_probe_command(&mut self, id: String) -> Result<(), CommandError> {
        self.peers.ensure_loaded(&self.db);
        let needle = id.trim();
        let peer = self
            .peers
            .registry
            .list()
            .into_iter()
            .find(|p| p.id == needle || p.name.eq_ignore_ascii_case(needle))
            .ok_or_else(|| {
                CommandError::new("unknown_peer", format!("未找到局域网节点：{needle}"))
            })?;
        self.peers.last_error.clear();
        self.spawn_peer_probe(peer);
        Ok(())
    }

    pub(crate) fn lan_peer_remove_command(&mut self, id: String) -> Result<(), CommandError> {
        let _ = self.peer_remove_command(id)?;
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use bern::agent::{InboundAuthorizer, InboundRequest};

    #[test]
    fn peer_server_config_status_probe_and_lifecycle() {
        let mut engine = ErikaEngine::default();
        // Configure with port 0 (OS ephemeral port), empty token (auto-generated), discoverable=false.
        let status_raw = engine
            .peer_configure_server_command(
                true,
                0,
                "Test Erika Host".into(),
                String::new(),
                "token_only".into(),
                false,
            )
            .unwrap();
        let status: Value = serde_json::from_str(&status_raw).unwrap();
        assert_eq!(status["bridge_enabled"], true);
        assert_eq!(status["server_enabled"], true);
        assert_eq!(status["server_running"], true);
        assert_eq!(status["device_name"], "Test Erika Host");
        assert_eq!(status["auth_mode"], "token_only");
        assert_eq!(status["has_token"], true);
        let bound_port = status["bound_port"].as_u64().unwrap();
        assert!(bound_port > 0);

        // Reveal token and confirm status JSON never leaks it.
        let token_val: Value =
            serde_json::from_str(&engine.peer_reveal_token_command().unwrap()).unwrap();
        let token = token_val["token"].as_str().unwrap().to_string();
        assert_eq!(token.len(), 64);
        assert!(!status_raw.contains(&token));
        // Confirm SQLite extension metadata does not store the plaintext token either.
        if let Some(saved_server) = engine.db.extension(EXT_SERVER) {
            assert!(!saved_server.contains(&token));
        }

        // Upsert self as a remote peer and probe live HTTP `/bern/agent/v1/info`.
        let upsert_raw = engine
            .peer_upsert_command(
                "local-self".into(),
                "Local Loopback".into(),
                format!("http://127.0.0.1:{bound_port}"),
                token.clone(),
                true,
                true,
                true,
            )
            .unwrap();
        assert!(!upsert_raw.contains(&token));
        let probe_raw = engine.peer_probe_command("local-self".into()).unwrap();
        let probe: Value = serde_json::from_str(&probe_raw).unwrap();
        assert_eq!(probe["ok"], true, "{probe_raw}");
        assert_eq!(probe["info"]["device_name"], "Test Erika Host");
        assert_eq!(probe["info"]["auth_mode"], "token_only");

        // Regenerating token hot-updates server so old peer token fails with 401.
        let regen_val: Value =
            serde_json::from_str(&engine.peer_regenerate_token_command().unwrap()).unwrap();
        let new_token = regen_val["token"].as_str().unwrap().to_string();
        assert_ne!(new_token, token);
        let failed_probe: Value =
            serde_json::from_str(&engine.peer_probe_command("local-self".into()).unwrap()).unwrap();
        assert_eq!(failed_probe["ok"], false);

        // Disabling peer bridge stops server and clears running state.
        let stopped: Value =
            serde_json::from_str(&engine.peer_set_enabled_command(false).unwrap()).unwrap();
        assert_eq!(stopped["bridge_enabled"], false);
        assert_eq!(stopped["server_running"], false);

        let removed: Value =
            serde_json::from_str(&engine.peer_remove_command("local-self".into()).unwrap()).unwrap();
        assert_eq!(removed["removed"], true);
    }

    #[test]
    fn inbound_approval_queue_blocks_and_unblocks_via_command() {
        let mut engine = ErikaEngine::default();
        let queue = Arc::clone(&engine.peers.inbound);
        let worker = std::thread::spawn(move || {
            queue.authorize(&InboundRequest::Ask {
                remote_addr: "192.168.1.50:54321".into(),
                prompt: "帮我查一下新番".into(),
                session_id: None,
            })
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            engine.peers_wake();
            if engine.state.peer_asking.is_some() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "peer_asking did not appear");
            std::thread::sleep(Duration::from_millis(10));
        }
        let asking = engine.state.peer_asking.as_ref().unwrap();
        assert_eq!(asking.remote_addr, "192.168.1.50:54321");
        assert!(asking.summary.contains("帮我查一下新番"));

        engine.peer_decide_inbound_command(true).unwrap();
        assert!(worker.join().unwrap());
        engine.peers_wake();
        assert!(engine.state.peer_asking.is_none());
    }

    #[test]
    fn default_open_mode_allows_tokenless_direct_probe_and_migrates_v1_default() {
        // Legacy v1 default (enabled=false, TokenOnly, no user_configured) smoothly upgrades to Open + enabled + discoverable.
        let mut migrated = ErikaEngine::default();
        migrated.db.set_extension(
            EXT_SERVER,
            Some(
                &json!({
                    "enabled": false,
                    "port": 19840,
                    "device_name": "Legacy Host",
                    "auth_mode": "token_only",
                    "discoverable": true,
                    "peer_id": "erika-legacy"
                })
                .to_string(),
            ),
        );
        migrated.sync_lan_peers_state();
        assert!(migrated.state.lan_peers.server_enabled);
        assert_eq!(migrated.state.lan_peers.auth_mode, LanPeerAuthMode::Open);
        assert!(migrated.state.lan_peers.discoverable);

        // Explicit user-disabled config (user_configured=true) is respected and NOT overwritten.
        let mut user_disabled = ErikaEngine::default();
        user_disabled.db.set_extension(
            EXT_SERVER,
            Some(
                &json!({
                    "enabled": false,
                    "port": 19840,
                    "device_name": "Quiet Host",
                    "auth_mode": "token_only",
                    "discoverable": false,
                    "peer_id": "erika-quiet",
                    "user_configured": true
                })
                .to_string(),
            ),
        );
        user_disabled.sync_lan_peers_state();
        assert!(!user_disabled.state.lan_peers.server_enabled);
        assert_eq!(
            user_disabled.state.lan_peers.auth_mode,
            LanPeerAuthMode::TokenOnly
        );

        // Live Open server starts without forcing a token and accepts empty-token direct probe.
        let mut engine = ErikaEngine::default();
        engine.peers.server_token.clear();
        let status_raw = engine
            .peer_configure_server_command(
                true,
                0,
                "Open Erika".into(),
                String::new(),
                "open".into(),
                false,
            )
            .unwrap();
        let status: Value = serde_json::from_str(&status_raw).unwrap();
        assert_eq!(status["server_running"], true);
        assert_eq!(status["auth_mode"], "open");
        assert!(engine.state.lan_peers.active);
        assert_eq!(engine.state.lan_peers.auth_mode, LanPeerAuthMode::Open);
        let bound_port = status["bound_port"].as_u64().unwrap();

        // Native upsert with empty token probes asynchronously and marks peer online.
        engine
            .lan_peer_upsert_command(
                "Direct Loopback".into(),
                format!("http://127.0.0.1:{bound_port}"),
                String::new(),
                LanPeerPermissions::Full,
            )
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            engine.peers_wake();
            if engine
                .state
                .lan_peers
                .peers
                .iter()
                .any(|p| p.name == "Direct Loopback" && p.status_text == "在线")
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "direct open peer probe did not succeed: {:?}",
                engine.state.lan_peers
            );
            std::thread::sleep(Duration::from_millis(10));
        }

        // Custom token set & clear updates redacted preview without exposing plaintext.
        engine
            .lan_peer_set_custom_token_command("my-super-secret-lan-token-1234".into())
            .unwrap();
        assert!(engine.state.lan_peers.has_token);
        assert_eq!(engine.state.lan_peers.token_preview, "my-s••••1234");
        engine
            .lan_peer_set_custom_token_command(String::new())
            .unwrap();
        assert!(!engine.state.lan_peers.has_token);
        assert!(engine.state.lan_peers.token_preview.is_empty());

        let peer_id = engine.state.lan_peers.peers[0].id.clone();
        engine.lan_peer_remove_command(peer_id).unwrap();
        assert!(engine.state.lan_peers.peers.is_empty());

        engine.peer_set_enabled_command(false).unwrap();
        assert!(!engine.state.lan_peers.active);
        assert!(!engine.peers.registry.auto_discover_enabled());
    }
}
