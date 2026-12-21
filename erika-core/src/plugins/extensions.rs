//! Plugin extensions for downloader resource search (`extend.resourceSearch`)
//! and AI assistant tool bridging (`extend.agentTools`).

use super::deadline::Deadline;
use super::pack::Pack;
use super::runtime::Purpose;
use super::{Done, completion, text_of};
use crate::ErikaEngine;
use bern::CommandError;
use erika_protocol::erika::{ResourceSearchItem, ResourceSearchSource, ResourceSearchState};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::Duration;

const RESOURCE_SEARCH_TIMEOUT: Duration = Duration::from_secs(30);
const PLUGIN_TOOL_TIMEOUT: Duration = Duration::from_secs(45);

/// A resource-search provider registered by an enabled plugin via `extend.resourceSearch`.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ResourceSearchProvider {
    pub title: String,
    pub sources: Vec<ResourceSearchSource>,
}

/// One AI assistant tool declared by an enabled plugin via `extend.agentTools`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PluginAgentTool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

/// An in-flight asynchronous resource search fanned out to matching plugins.
pub(crate) struct ActiveResourceSearch {
    pub tag: u64,
    pub query: String,
    pub source: String,
    pub pending_plugins: Vec<String>,
    pub booting_plugins: HashSet<String>,
    pub items: Vec<ResourceSearchItem>,
    pub seen_magnets: HashSet<String>,
    pub errors: Vec<String>,
    pub _deadline: Option<Deadline>,
}

/// An in-flight AI tool invocation waiting for a plugin's `pluginInvokeTool`.
pub(crate) struct PendingToolCall {
    pub plugin_id: String,
    pub result: Option<Result<Value, String>>,
}

pub(crate) fn closed_resource_search() -> ResourceSearchState {
    ResourceSearchState::default()
}

fn format_item_meta(source: &str, fansub: &str, size: &str, date: &str) -> String {
    let parts: Vec<&str> = [source, fansub, size, date]
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    parts.join(" · ")
}

fn parse_resource_items(
    plugin_id: &str,
    value: Option<&Value>,
    seen_magnets: &mut HashSet<String>,
    out: &mut Vec<ResourceSearchItem>,
) -> Option<String> {
    let value = value?;
    let error = value
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let list = value
        .as_array()
        .or_else(|| value.get("items").and_then(Value::as_array));
    if let Some(items) = list {
        for (index, item) in items.iter().enumerate() {
            let title = text_of(item, "title").trim().to_string();
            let magnet = text_of(item, "magnet").trim().to_string();
            if title.is_empty() || magnet.is_empty() {
                continue;
            }
            if !seen_magnets.insert(magnet.clone()) {
                continue;
            }
            let raw_id = text_of(item, "id").trim().to_string();
            let id = if raw_id.is_empty() || out.iter().any(|existing| existing.id == raw_id) {
                format!("{plugin_id}:{index}:{}", out.len())
            } else {
                raw_id
            };
            let size = text_of(item, "size").trim().to_string();
            let date = text_of(item, "date").trim().to_string();
            let fansub = text_of(item, "fansub").trim().to_string();
            let source = text_of(item, "source").trim().to_string();
            let meta = format_item_meta(&source, &fansub, &size, &date);
            let first = out.is_empty();
            out.push(ResourceSearchItem {
                id,
                title,
                magnet,
                size,
                date,
                fansub,
                source,
                meta,
                first,
            });
        }
    }
    error
}

impl ErikaEngine {
    /// Handle `extend.resourceSearch(config)` from a plugin.
    pub(super) fn register_resource_search(&mut self, id: &str, pack: &Pack, args: &[Value]) {
        let entry = self.plugins.extensions.entry(id.into()).or_default();
        match args.first() {
            Some(Value::Bool(false)) | Some(Value::Null) => {
                entry.resource_search = None;
            }
            Some(Value::Object(map)) => {
                let title = map
                    .get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| pack.name.clone());
                let mut sources = Vec::new();
                if let Some(list) = map.get("sources").and_then(Value::as_array) {
                    for item in list {
                        let source_id = text_of(item, "id").trim().to_string();
                        if source_id.is_empty() {
                            continue;
                        }
                        if sources
                            .iter()
                            .any(|existing: &ResourceSearchSource| existing.id == source_id)
                        {
                            continue;
                        }
                        let raw_name = text_of(item, "name").trim().to_string();
                        let name = if raw_name.is_empty() {
                            source_id.clone()
                        } else {
                            raw_name
                        };
                        sources.push(ResourceSearchSource {
                            id: source_id,
                            name,
                        });
                    }
                }
                entry.resource_search = Some(ResourceSearchProvider { title, sources });
            }
            _ => {
                entry.resource_search = Some(ResourceSearchProvider {
                    title: pack.name.clone(),
                    sources: Vec::new(),
                });
            }
        }
        self.apply_extensions();
    }

    /// Handle `extend.agentTools(tools)` from a plugin.
    pub(super) fn register_agent_tools(&mut self, id: &str, args: &[Value]) {
        let mut tools = Vec::new();
        if let Some(list) = args.first().and_then(Value::as_array) {
            for item in list {
                let name = text_of(item, "name").trim().to_string();
                if name.is_empty()
                    || tools
                        .iter()
                        .any(|existing: &PluginAgentTool| existing.name == name)
                {
                    continue;
                }
                let description = text_of(item, "description").trim().to_string();
                let parameters = item
                    .get("parameters")
                    .filter(|v| v.is_object())
                    .cloned()
                    .unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
                tools.push(PluginAgentTool {
                    name,
                    description,
                    parameters,
                });
            }
        }
        self.plugins
            .extensions
            .entry(id.into())
            .or_default()
            .agent_tools = tools;
        self.apply_extensions();
    }

    /// Project registered resource search providers & agent tools to UI state and peer host.
    pub(super) fn sync_plugin_extensions_state(&mut self) {
        let mut has_provider = false;
        let mut sources: Vec<ResourceSearchSource> = Vec::new();
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                if !self.plugins.is_enabled_active(&plugin.pack.id) {
                    continue;
                }
                let Some(ext) = self.plugins.extensions.get(&plugin.pack.id) else {
                    continue;
                };
                if let Some(provider) = &ext.resource_search {
                    has_provider = true;
                    for source in &provider.sources {
                        if !sources.iter().any(|existing| existing.id == source.id) {
                            sources.push(source.clone());
                        }
                    }
                }
            }
        }
        self.state.has_resource_search = has_provider;
        self.state.resource_search_sources = sources;
        if !has_provider {
            self.state.resource_search.open = false;
            self.state.resource_search.searching = false;
            self.plugins.active_resource_search = None;
        } else if !self.state.resource_search.source.is_empty()
            && !self
                .state
                .resource_search_sources
                .iter()
                .any(|s| s.id == self.state.resource_search.source)
        {
            self.state.resource_search.source.clear();
        }
        #[cfg(feature = "bern-agent")]
        self.peers
            .set_plugin_tools_hint(self.plugin_tools_context_hint().unwrap_or_default());
    }

    pub(crate) fn open_resource_search_command(&mut self) -> Result<(), CommandError> {
        if !self.state.has_resource_search {
            return Err(CommandError::new(
                "no_resource_search",
                "当前没有启用资源搜索插件",
            ));
        }
        // Warm up any dormant enabled resource-search plugins in the background
        // so they are ready by the time the user submits a query.
        if self.state.features.plugins {
            let dormant: Vec<String> = self
                .plugins
                .installed
                .iter()
                .filter(|plugin| {
                    let id = &plugin.pack.id;
                    self.plugins.is_enabled_active(id)
                        && !self.plugins.runtimes.contains_key(id)
                        && (plugin.hints.has_resource_search
                            || self
                                .plugins
                                .extensions
                                .get(id)
                                .is_some_and(|ext| ext.resource_search.is_some()))
                })
                .map(|plugin| plugin.pack.id.clone())
                .collect();
            for id in dormant {
                self.start_runtime(&id);
            }
        }
        self.state.resource_search.open = true;
        self.state.resource_search.error.clear();
        Ok(())
    }

    pub(crate) fn close_resource_search_command(&mut self) -> Result<(), CommandError> {
        self.state.resource_search.open = false;
        self.state.resource_search.searching = false;
        if let Some(active) = self.plugins.active_resource_search.take() {
            self.plugins.later.remove(&active.tag);
        }
        Ok(())
    }

    pub(crate) fn set_resource_search_source_command(
        &mut self,
        source: String,
    ) -> Result<(), CommandError> {
        let source = source.trim().to_string();
        if !source.is_empty()
            && !self
                .state
                .resource_search_sources
                .iter()
                .any(|s| s.id == source)
        {
            return Err(CommandError::new(
                "unknown_source",
                format!("未知的资源搜索来源：{source}"),
            ));
        }
        let changed = self.state.resource_search.source != source;
        self.state.resource_search.source = source.clone();
        if changed
            && self.state.resource_search.open
            && !self.state.resource_search.query.is_empty()
        {
            let query = self.state.resource_search.query.clone();
            return self.search_resources_command(query, source);
        }
        Ok(())
    }

    pub(crate) fn search_resources_command(
        &mut self,
        query: String,
        source: String,
    ) -> Result<(), CommandError> {
        let query = query.trim().to_string();
        let source = source.trim().to_string();
        if let Some(previous) = self.plugins.active_resource_search.take() {
            self.plugins.later.remove(&previous.tag);
        }
        self.state.resource_search.query = query.clone();
        self.state.resource_search.source = source.clone();
        self.state.resource_search.error.clear();
        self.state.resource_search.items.clear();
        self.state.resource_search.has_items = false;
        if query.is_empty() {
            self.state.resource_search.searching = false;
            return Ok(());
        }
        let mut providers = Vec::new();
        let mut ready_providers = Vec::new();
        let mut booting_plugins = HashSet::new();
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                if !self.plugins.is_enabled_active(&plugin.pack.id) {
                    continue;
                }
                let Some(provider) = self
                    .plugins
                    .extensions
                    .get(&plugin.pack.id)
                    .and_then(|ext| ext.resource_search.as_ref())
                else {
                    continue;
                };
                if source.is_empty()
                    || provider.sources.is_empty()
                    || provider.sources.iter().any(|s| s.id == source)
                {
                    let id = plugin.pack.id.clone();
                    providers.push(id.clone());
                    if plugin.loaded && self.plugins.runtimes.contains_key(&id) {
                        ready_providers.push(id);
                    } else {
                        booting_plugins.insert(id);
                    }
                }
            }
        }
        if providers.is_empty() {
            self.state.resource_search.searching = false;
            self.state.resource_search.error = "没有可用的资源搜索插件".into();
            return Ok(());
        }
        self.plugins.next_tag += 1;
        let tag = self.plugins.next_tag;
        let expire = completion(&self.plugins.inbox, move |()| {
            Done::ResourceSearchTimeout(tag)
        });
        let deadline = Some(Deadline::after(RESOURCE_SEARCH_TIMEOUT, move || expire(())));
        let to_start: Vec<String> = booting_plugins.iter().cloned().collect();
        self.plugins.active_resource_search = Some(ActiveResourceSearch {
            tag,
            query: query.clone(),
            source: source.clone(),
            pending_plugins: providers,
            booting_plugins,
            items: Vec::new(),
            seen_magnets: HashSet::new(),
            errors: Vec::new(),
            _deadline: deadline,
        });
        self.state.resource_search.searching = true;
        let payload = json!({
            "query": query,
            "source": source,
            "page": 1,
        });
        for id in ready_providers {
            let snapshot = self.plugin_snapshot(&id);
            self.plugins.invoke(
                &id,
                "searchResources",
                Some(&payload),
                &snapshot,
                tag,
                Purpose::ResourceSearch(tag),
            );
        }
        for id in to_start {
            self.start_runtime(&id);
        }
        self.plugins_wake();
        Ok(())
    }

    pub(super) fn resource_search_plugin_loaded(&mut self, id: &str) {
        let dispatch = self
            .plugins
            .active_resource_search
            .as_mut()
            .and_then(|active| {
                active
                    .booting_plugins
                    .remove(id)
                    .then(|| (active.tag, active.query.clone(), active.source.clone()))
            });
        let Some((tag, query, source)) = dispatch else {
            return;
        };
        let payload = json!({
            "query": query,
            "source": source,
            "page": 1,
        });
        let snapshot = self.plugin_snapshot(id);
        self.plugins.invoke(
            id,
            "searchResources",
            Some(&payload),
            &snapshot,
            tag,
            Purpose::ResourceSearch(tag),
        );
    }

    pub(super) fn resource_search_plugin_failed(&mut self, id: &str, error: &str) {
        let Some(tag) = self
            .plugins
            .active_resource_search
            .as_mut()
            .and_then(|active| active.booting_plugins.remove(id).then_some(active.tag))
        else {
            return;
        };
        self.resource_search_answered(id, tag, None, Some(error.to_string()));
    }

    pub(super) fn resource_search_answered(
        &mut self,
        id: &str,
        tag: u64,
        value: Option<Value>,
        error: Option<String>,
    ) {
        let Some(active) = self.plugins.active_resource_search.as_mut() else {
            return;
        };
        if active.tag != tag {
            return;
        }
        active.pending_plugins.retain(|plugin_id| plugin_id != id);
        if let Some(err) = error.filter(|e| !e.trim().is_empty()) {
            active.errors.push(err);
        } else if let Some(err) = parse_resource_items(
            id,
            value.as_ref(),
            &mut active.seen_magnets,
            &mut active.items,
        ) {
            active.errors.push(err);
        }
        self.state.resource_search.items = active.items.clone();
        self.state.resource_search.has_items = !self.state.resource_search.items.is_empty();
        if active.pending_plugins.is_empty() {
            let active = self.plugins.active_resource_search.take().unwrap();
            self.plugins.later.remove(&active.tag);
            self.state.resource_search.searching = false;
            if self.state.resource_search.items.is_empty() && !active.errors.is_empty() {
                self.state.resource_search.error = active.errors.join("；");
            }
        }
    }

    pub(super) fn resource_search_timeout(&mut self, tag: u64) {
        if self
            .plugins
            .active_resource_search
            .as_ref()
            .is_some_and(|active| active.tag == tag)
        {
            self.plugins.active_resource_search = None;
            self.plugins.later.remove(&tag);
            self.state.resource_search.searching = false;
            if self.state.resource_search.items.is_empty() {
                self.state.resource_search.error = "搜索超时，请重试".into();
            }
        }
    }

    pub(super) fn resource_search_plugin_stopped(&mut self, id: &str) {
        let Some(tag) = self
            .plugins
            .active_resource_search
            .as_ref()
            .filter(|active| active.pending_plugins.iter().any(|p| p == id))
            .map(|active| active.tag)
        else {
            return;
        };
        self.resource_search_answered(id, tag, None, Some("资源搜索插件已停用".into()));
    }

    pub(crate) fn preview_searched_resource_command(
        &mut self,
        magnet: String,
    ) -> Result<(), CommandError> {
        let magnet = magnet.trim().to_string();
        if magnet.is_empty() {
            return Err(CommandError::new("invalid_arguments", "磁力链接不能为空"));
        }
        self.close_resource_search_command()?;
        #[cfg(not(feature = "bern-module-downloads"))]
        {
            let _ = magnet;
            return Err(CommandError::new(
                "module_unavailable",
                "此版本未包含下载模块",
            ));
        }
        #[cfg(feature = "bern-module-downloads")]
        {
            if !self.state.features.downloads {
                return Err(CommandError::new("module_disabled", "下载模块已停用"));
            }
            erika_downloads_protocol::downloads::calls::open_add();
            erika_downloads_protocol::downloads::calls::read_link(magnet);
            Ok(())
        }
    }

    pub(crate) fn add_searched_resource_command(
        &mut self,
        magnet: String,
    ) -> Result<(), CommandError> {
        let magnet = magnet.trim().to_string();
        if magnet.is_empty() {
            return Err(CommandError::new("invalid_arguments", "磁力链接不能为空"));
        }
        self.close_resource_search_command()?;
        #[cfg(not(feature = "bern-module-downloads"))]
        {
            let _ = magnet;
            return Err(CommandError::new(
                "module_unavailable",
                "此版本未包含下载模块",
            ));
        }
        #[cfg(feature = "bern-module-downloads")]
        {
            if !self.state.features.downloads {
                return Err(CommandError::new("module_disabled", "下载模块已停用"));
            }
            erika_downloads_protocol::downloads::calls::add(magnet);
            Ok(())
        }
    }

    /// JSON array of all AI tools registered by enabled plugins (`erika.plugin_tools`).
    pub(crate) fn plugin_tools_json(&self) -> String {
        let mut list = Vec::new();
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                if !self.plugins.is_enabled_active(&plugin.pack.id) {
                    continue;
                }
                let Some(ext) = self.plugins.extensions.get(&plugin.pack.id) else {
                    continue;
                };
                for tool in &ext.agent_tools {
                    list.push(json!({
                        "plugin_id": plugin.pack.id,
                        "plugin_name": plugin.pack.name,
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": tool.parameters,
                    }));
                }
            }
        }
        Value::Array(list).to_string()
    }

    /// Compact context snippet describing registered plugin AI tools for assistant turns.
    #[cfg(feature = "bern-agent")]
    pub(crate) fn plugin_tools_context_hint(&self) -> Option<String> {
        let mut lines = Vec::new();
        if self.state.features.plugins {
            for plugin in &self.plugins.installed {
                if !self.plugins.is_enabled_active(&plugin.pack.id) {
                    continue;
                }
                let Some(ext) = self.plugins.extensions.get(&plugin.pack.id) else {
                    continue;
                };
                for tool in &ext.agent_tools {
                    let params = tool.parameters.to_string();
                    let params_preview: String = params.chars().take(240).collect();
                    lines.push(format!(
                        "- plugin_id=\"{}\", tool=\"{}\" ({}): {} | parameters={}",
                        plugin.pack.id,
                        plugin.pack.name,
                        tool.name,
                        tool.description,
                        params_preview
                    ));
                }
            }
        }
        if lines.is_empty() {
            return None;
        }
        Some(format!(
            "已启用的 Erika 插件工具（通过 CLI 命令 `erika.call_plugin_tool` 调用，参数为 `plugin_id`、`tool`、`args_json`；可用 `erika.plugin_tools` 查询完整定义）：\n{}",
            lines.join("\n")
        ))
    }

    /// Invoke a tool registered by an enabled plugin via `extend.agentTools`.
    pub(crate) fn call_plugin_tool_command(
        &mut self,
        plugin_id: String,
        tool: String,
        args_json: String,
    ) -> Result<String, CommandError> {
        let plugin_id = plugin_id.trim().to_string();
        let tool = tool.trim().to_string();
        if plugin_id.is_empty() || tool.is_empty() {
            return Err(CommandError::new(
                "invalid_arguments",
                "plugin_id 与 tool 不能为空",
            ));
        }
        if !self.state.features.plugins || !self.plugins.is_enabled_active(&plugin_id) {
            return Err(CommandError::new(
                "unknown_plugin",
                format!("插件 {plugin_id} 未启用或未运行"),
            ));
        }
        if !self.plugins.runtimes.contains_key(&plugin_id)
            || !self.plugins.find(&plugin_id).is_some_and(|p| p.loaded)
        {
            if !self.ensure_runtime_sync(&plugin_id) {
                let reason = self
                    .plugins
                    .find(&plugin_id)
                    .map(|p| p.error.clone())
                    .filter(|e| !e.is_empty())
                    .unwrap_or_else(|| format!("插件 {plugin_id} 启动失败"));
                return Err(CommandError::new("plugin_tool_failed", reason));
            }
        }
        let declared = self
            .plugins
            .extensions
            .get(&plugin_id)
            .is_some_and(|ext| ext.agent_tools.iter().any(|t| t.name == tool));
        if !declared {
            return Err(CommandError::new(
                "unknown_tool",
                format!("插件 {plugin_id} 未注册工具 {tool}"),
            ));
        }
        let normalized_args = if args_json.trim().is_empty() {
            "{}".to_string()
        } else {
            serde_json::from_str::<Value>(&args_json)
                .map_err(|err| {
                    CommandError::new(
                        "invalid_arguments",
                        format!("args_json 不是合法 JSON：{err}"),
                    )
                })?
                .to_string()
        };
        self.plugins.next_tag += 1;
        let tag = self.plugins.next_tag;
        self.plugins.tool_calls.insert(
            tag,
            PendingToolCall {
                plugin_id: plugin_id.clone(),
                result: None,
            },
        );
        let payload = json!({
            "name": tool,
            "argsJson": normalized_args,
        });
        let snapshot = self.plugin_snapshot(&plugin_id);
        self.plugins.invoke(
            &plugin_id,
            "invokeTool",
            Some(&payload),
            &snapshot,
            tag,
            Purpose::Tool(tag),
        );

        #[cfg(target_arch = "wasm32")]
        {
            self.plugins_wake();
            let pending = self.plugins.tool_calls.remove(&tag);
            self.plugins.later.remove(&tag);
            return match pending.and_then(|entry| entry.result) {
                Some(Ok(value)) => Ok(value.to_string()),
                Some(Err(err)) => Err(CommandError::new("plugin_tool_failed", err)),
                None => Err(CommandError::new(
                    "plugin_tool_timeout",
                    "网页版暂不支持等待异步插件工具调用",
                )),
            };
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let deadline = std::time::Instant::now() + PLUGIN_TOOL_TIMEOUT;
            loop {
                self.plugins_wake();
                if self
                    .plugins
                    .tool_calls
                    .get(&tag)
                    .is_some_and(|entry| entry.result.is_some())
                {
                    let entry = self.plugins.tool_calls.remove(&tag).unwrap();
                    self.plugins.later.remove(&tag);
                    return match entry.result.unwrap() {
                        Ok(value) => Ok(value.to_string()),
                        Err(err) => Err(CommandError::new("plugin_tool_failed", err)),
                    };
                }
                if std::time::Instant::now() >= deadline {
                    self.plugins.tool_calls.remove(&tag);
                    self.plugins.later.remove(&tag);
                    return Err(CommandError::new(
                        "plugin_tool_timeout",
                        format!("插件工具 {plugin_id}/{tool} 调用超时（45 秒）"),
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    pub(super) fn plugin_tool_answered(
        &mut self,
        id: &str,
        tag: u64,
        value: Option<Value>,
        error: Option<String>,
    ) {
        let Some(entry) = self.plugins.tool_calls.get_mut(&tag) else {
            return;
        };
        if entry.plugin_id != id || entry.result.is_some() {
            return;
        }
        entry.result = Some(match error {
            Some(err) => Err(err),
            None => Ok(value.unwrap_or(Value::Null)),
        });
        self.plugins.later.remove(&tag);
    }

    pub(super) fn plugin_tool_stopped(&mut self, id: &str) {
        for entry in self.plugins.tool_calls.values_mut() {
            if entry.plugin_id == id && entry.result.is_none() {
                entry.result = Some(Err("插件已停用".into()));
            }
        }
    }
}
