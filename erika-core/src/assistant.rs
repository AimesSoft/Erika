//! The window and sheet observe the same engine-owned conversation.
use erika_protocol::erika::{ChatHistory, ChatProvider, ChatState};
#[cfg(feature = "bern-agent")]
mod history;
#[cfg(feature = "bern-agent")]
pub(crate) mod peers;

pub(super) fn initial() -> ChatState {
    ChatState {
        threads: vec![],
        thread_id: String::new(),
        history_revision: 0,
        opened: 0,
        available: cfg!(feature = "bern-agent"),
        enabled: cfg!(feature = "bern-agent"),
        provider: ChatProvider::Api,
        cli_supported: false,
        endpoint: String::new(),
        model: String::new(),
        cli_command: String::new(),
        detected_agy: String::new(),
        detected_claude: String::new(),
        detected_codex: String::new(),
        profile_rev: 0,
        has_key: false,
        notice: String::new(),
        busy: false,
        chatting: false,
        empty: true,
        groups: vec![],
        last_id: 0,
        scroll_tick: 0,
        sent: 0,
        saved: 0,
        approval: false,
        approval_text: String::new(),
    }
}

#[cfg(feature = "bern-agent")]
pub(super) fn history_rows(chat: &ChatState, text: &str, recent: bool) -> ChatHistory {
    history::listing(
        &chat.threads,
        text,
        recent,
        chrono::Local::now().date_naive(),
    )
}

#[cfg(not(feature = "bern-agent"))]
pub(super) fn history_rows(_: &ChatState, _: &str, _: bool) -> ChatHistory {
    ChatHistory {
        rows: Vec::new(),
        empty: true,
    }
}

#[cfg(not(feature = "bern-agent"))]
mod inactive {
    use crate::ErikaEngine;
    use bern::CommandError;
    fn disabled() -> Result<(), CommandError> {
        Err(CommandError::new("disabled", "Assistant unavailable"))
    }
    impl ErikaEngine {
        pub(crate) fn set_assistant_enabled(&mut self, _enabled: bool) {}
        pub(crate) fn assistant_save(
            &mut self,
            _provider: super::ChatProvider,
            _endpoint: String,
            _model: String,
            _cli_command: String,
            _key: String,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_test(
            &mut self,
            _provider: super::ChatProvider,
            _endpoint: String,
            _model: String,
            _cli_command: String,
            _key: String,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_clear_key(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_ask(
            &mut self,
            _prompt: String,
            _context: String,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_cancel(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_approve(&mut self, _allow: bool) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_open_thread(&mut self, _id: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_rename_thread(
            &mut self,
            _id: String,
            _title: String,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_delete_thread(&mut self, _id: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_new_chat(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_set_reasoning_open(
            &mut self,
            _id: i64,
            _expanded: bool,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn peer_set_enabled_command(&mut self, _enabled: bool) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_status_command(&mut self) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn peer_configure_server_command(
            &mut self,
            _enabled: bool,
            _port: i64,
            _device_name: String,
            _auth_token: String,
            _auth_mode: String,
            _discoverable: bool,
        ) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_reveal_token_command(&mut self) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_regenerate_token_command(&mut self) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn peer_upsert_command(
            &mut self,
            _id: String,
            _name: String,
            _base_url: String,
            _token: String,
            _enabled: bool,
            _allow_delegate: bool,
            _allow_cli: bool,
        ) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_remove_command(&mut self, _id: String) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_discover_command(&mut self, _timeout_ms: i64) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_probe_command(&mut self, _id: String) -> Result<String, CommandError> {
            Err(CommandError::new("disabled", "Assistant unavailable"))
        }
        pub(crate) fn peer_decide_inbound_command(&mut self, _allow: bool) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_enabled_command(&mut self, _enabled: bool) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_discoverable_command(&mut self, _discoverable: bool) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_auth_mode_command(
            &mut self,
            _mode: erika_protocol::erika::LanPeerAuthMode,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_device_name_command(&mut self, _name: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_port_command(&mut self, _port: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_set_custom_token_command(&mut self, _token: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_copy_url_command(&mut self, _url: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_copy_token_command(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_regenerate_token_command(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_scan_command(&mut self) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_upsert_command(
            &mut self,
            _name: String,
            _base_url: String,
            _token: String,
            _permissions: erika_protocol::erika::LanPeerPermissions,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_probe_command(&mut self, _id: String) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn lan_peer_remove_command(&mut self, _id: String) -> Result<(), CommandError> {
            disabled()
        }
    }
}
#[cfg(feature = "bern-agent")]
pub(super) use active::Runtime;
#[cfg(feature = "bern-agent")]
mod active {
    use super::history::{SavedLine, Transcript, store};
    use crate::ErikaEngine;
    use bern::CommandError;
    use erika_protocol::erika::{
        ChatActivity, ChatGroup, ChatLine, ChatRole, ChatState, ChatThread,
    };
    use std::sync::Arc;
    /// Commands the built-in assistant must never see or execute:
    /// - its own settings, history, recursion and approval controls;
    /// - plaintext credential / passphrase submission;
    /// - internal bridge dispatchers that would bypass per-command checks.
    const DENIED_COMMANDS: &[&str] = &[
        "erika.chat_save",
        "erika.chat_test",
        "erika.chat_clear_key",
        "erika.chat_ask",
        "erika.chat_cancel",
        "erika.chat_approve",
        "erika.chat_new_chat",
        "erika.chat_open_thread",
        "erika.chat_rename_thread",
        "erika.chat_delete_thread",
        "erika.chat_set_reasoning_open",
        "erika.chat_history",
        "erika.sign_in",
        "erika.submit_account_login",
        "erika.bangumi_sign_in",
        "sync.set_webdav",
        "sync.set_passphrase",
        "erika.remote_control",
        "erika.browser_file",
        "erika.browser_exchange",
        "erika.peer_set_enabled",
        "erika.peer_status",
        "erika.peer_configure_server",
        "erika.peer_reveal_token",
        "erika.peer_regenerate_token",
        "erika.peer_upsert",
        "erika.peer_remove",
        "erika.peer_discover",
        "erika.peer_probe",
        "erika.peer_decide_inbound",
        "erika.lan_peer_set_enabled",
        "erika.lan_peer_set_discoverable",
        "erika.lan_peer_set_auth_mode",
        "erika.lan_peer_set_device_name",
        "erika.lan_peer_set_port",
        "erika.lan_peer_set_custom_token",
        "erika.lan_peer_copy_url",
        "erika.lan_peer_copy_token",
        "erika.lan_peer_regenerate_token",
        "erika.lan_peer_scan",
        "erika.lan_peer_upsert",
        "erika.lan_peer_probe",
        "erika.lan_peer_remove",
    ];
    pub(super) fn cli_policy() -> agent::CliPolicy {
        agent::CliPolicy::allow_all()
            .deny_many(DENIED_COMMANDS.iter().copied())
            .deny_state("chat.*")
    }
    fn is_denied_command(target: &str) -> bool {
        target.starts_with("erika.chat_")
            || target.starts_with("erika.peer_")
            || target.starts_with("erika.lan_peer_")
            || DENIED_COMMANDS.contains(&target)
    }
    /// Operations that write/overwrite remote cloud data, change remote account
    /// state, delete downloaded files, or install/uninstall external plugins.
    /// Everything else inside the sandboxed app runs automatically.
    fn is_cloud_overwrite_command(target: &str) -> bool {
        matches!(
            target,
            "erika.bangumi_update_collection"
                | "erika.bangumi_mark_episodes"
                | "anime.set_status"
                | "anime.rate"
                | "anime.pick_score"
                | "anime.submit_review"
                | "anime.mark_episode"
                | "erika.send_danmaku"
                | "sync.sync_now"
                | "sync.clear_webdav"
                | "sync.import_from"
                | "erika.sign_out"
                | "erika.bangumi_sign_out"
                | "downloads.delete"
                | "erika.install_plugin"
                | "erika.import_plugin"
                | "erika.uninstall_plugin"
        )
    }
    pub(super) fn permission(action: &Action) -> Decision {
        match action {
            Action::WebSearch { source, .. } if source == "DeepSeek" => Decision::Allow,
            Action::Command {
                target, read_only, ..
            } => {
                if is_denied_command(target) {
                    Decision::Deny
                } else if *read_only {
                    Decision::Allow
                } else if is_cloud_overwrite_command(target) {
                    Decision::Ask
                } else {
                    Decision::Allow
                }
            }
            Action::RememberSkill { .. } => Decision::Allow,
            Action::RemotePeer { .. } => Decision::Allow,
            Action::Plugin { .. } => Decision::Ask,
            _ => Decision::Deny,
        }
    }

    fn status_display_label(raw: &str) -> &'static str {
        match raw.trim().to_ascii_lowercase().as_str() {
            "wish" | "want" | "想看" => "想看",
            "do" | "watching" | "在看" => "在看",
            "collect" | "watched" | "completed" | "看过" => "看过",
            "on_hold" | "onhold" | "paused" | "搁置" => "搁置",
            "dropped" | "抛弃" => "抛弃",
            _ => "指定状态",
        }
    }

    fn truncate_preview(text: &str, max_chars: usize) -> String {
        let trimmed = text.trim();
        let mut chars = trimmed.chars();
        let prefix: String = chars.by_ref().take(max_chars).collect();
        if chars.next().is_some() {
            format!("{prefix}…")
        } else {
            prefix
        }
    }

    fn describe_command_approval(target: &str, params: &serde_json::Value) -> String {
        match target {
            "erika.bangumi_update_collection" => {
                let subject = params
                    .get("subject_id")
                    .and_then(|v| v.as_i64())
                    .map(|id| format!("（条目 #{id}）"))
                    .unwrap_or_default();
                let mut changes = Vec::new();
                if let Some(status) = params.get("status").and_then(|v| v.as_str()) {
                    changes.push(format!("状态改为「{}」", status_display_label(status)));
                }
                if let Some(score) = params.get("score").and_then(|v| v.as_i64()) {
                    if score == 0 {
                        changes.push("清除评分".into());
                    } else {
                        changes.push(format!("评分改为 {score} 分"));
                    }
                }
                if let Some(comment) = params.get("comment").and_then(|v| v.as_str()) {
                    if comment.trim().is_empty() {
                        changes.push("清空短评".into());
                    } else {
                        changes.push(format!("短评改为「{}」", truncate_preview(comment, 40)));
                    }
                }
                if let Some(tags) = params.get("tags").and_then(|v| v.as_str()) {
                    if tags.trim().is_empty() {
                        changes.push("清空标签".into());
                    } else {
                        changes.push(format!("标签改为「{}」", truncate_preview(tags, 30)));
                    }
                }
                if let Some(private) = params.get("private").and_then(|v| v.as_bool()) {
                    changes.push(if private { "设为仅自己可见" } else { "设为公开可见" }.into());
                }
                if changes.is_empty() {
                    format!("更新 Bangumi 云端收藏{subject}")
                } else {
                    format!("更新 Bangumi 云端收藏{subject}：{}", changes.join("、"))
                }
            }
            "erika.bangumi_mark_episodes" => {
                let subject = params
                    .get("subject_id")
                    .and_then(|v| v.as_i64())
                    .map(|id| format!("（条目 #{id}）"))
                    .unwrap_or_default();
                let count = params
                    .get("episode_ids")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let watched = params
                    .get("watched")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let action = if watched { "标记为「已看」" } else { "取消「已看」标记" };
                if count > 0 {
                    format!("更新 Bangumi 云端分集进度{subject}：将 {count} 集{action}")
                } else {
                    format!("更新 Bangumi 云端分集进度{subject}：{action}")
                }
            }
            "anime.rate" => match params.get("score").and_then(|v| v.as_i64()) {
                Some(0) => "清除当前作品在 Bangumi 的云端评分".into(),
                Some(score) => format!("将当前作品在 Bangumi 的云端评分修改为 {score} 分"),
                None => "修改当前作品在 Bangumi 的云端评分".into(),
            },
            "anime.pick_score" => "修改当前作品在 Bangumi 的云端评分".into(),
            "anime.set_status" => {
                if let Some(status) = params.get("status").and_then(|v| v.as_str()) {
                    format!(
                        "将当前作品的追番状态修改为「{}」并同步到云端账号",
                        status_display_label(status)
                    )
                } else {
                    "修改当前作品的追番状态并同步到云端账号".into()
                }
            }
            "anime.submit_review" => {
                if let Some(text) = params.get("text").and_then(|v| v.as_str()) {
                    if text.trim().is_empty() {
                        "清空当前作品在 Bangumi 的云端短评".into()
                    } else {
                        format!(
                            "更新当前作品在 Bangumi 的云端短评：「{}」",
                            truncate_preview(text, 48)
                        )
                    }
                } else {
                    "更新当前作品在 Bangumi 的云端短评".into()
                }
            }
            "anime.mark_episode" => {
                let watched = params
                    .get("watched")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if watched {
                    "将当前作品的指定剧集标记为「已看」并同步到云端账号".into()
                } else {
                    "取消当前作品指定剧集的「已看」标记并同步到云端账号".into()
                }
            }
            "erika.send_danmaku" => {
                if let Some(text) = params
                    .get("text")
                    .or_else(|| params.get("comment"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    format!("向云端发送一条公开弹幕：「{}」", truncate_preview(text, 40))
                } else {
                    "向云端发送一条公开弹幕".into()
                }
            }
            "sync.sync_now" => "立即执行 WebDAV 云同步，可能会上传或覆写云端备份数据".into(),
            "sync.clear_webdav" => "清除已保存的 WebDAV 云同步配置".into(),
            "sync.import_from" => "从外部备份文件导入并覆写本地数据".into(),
            "erika.sign_out" => "退出当前弹弹play 账号".into(),
            "erika.bangumi_sign_out" => "退出当前 Bangumi 账号".into(),
            "downloads.delete" => "删除下载任务及对应的本地文件".into(),
            "erika.install_plugin" => "安装外部插件扩展".into(),
            "erika.import_plugin" => "从本地包导入外部插件扩展".into(),
            "erika.uninstall_plugin" => "卸载已安装的插件扩展".into(),
            _ => "执行可能影响云端或外部数据的操作".into(),
        }
    }

    fn describe_approval(action: &Action) -> String {
        match action {
            Action::Command { target, params, .. } => describe_command_approval(target, params),
            Action::RememberSkill { skill } => {
                format!("保存可复用技巧「{}」", skill.when_to_use)
            }
            Action::ForgetSkill { id } => format!("移除可复用技巧「{id}」"),
            Action::Plugin { id, operation, .. } => {
                let verb = match operation.as_str() {
                    "install" => "安装",
                    "uninstall" | "remove" => "卸载",
                    "update" => "更新",
                    _ => "修改",
                };
                format!("{verb}插件「{id}」")
            }
            Action::WebSearch { query, .. } => format!("联网搜索「{}」", truncate_preview(query, 40)),
            Action::RemotePeer { peer, detail, .. } => {
                format!("向局域网设备「{peer}」发送请求：{}", truncate_preview(detail, 40))
            }
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct ApprovalVerdict {
        need_confirm: bool,
        text: String,
    }

    fn parse_approval_review(raw: Option<&str>, fallback: &str) -> ApprovalVerdict {
        let Some(raw) = raw else {
            return ApprovalVerdict {
                need_confirm: true,
                text: fallback.to_string(),
            };
        };
        let trimmed = raw.trim();
        let json_slice = match (trimmed.find('{'), trimmed.rfind('}')) {
            (Some(start), Some(end)) if end > start => &trimmed[start..=end],
            _ => {
                return ApprovalVerdict {
                    need_confirm: true,
                    text: fallback.to_string(),
                };
            }
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(json_slice) else {
            return ApprovalVerdict {
                need_confirm: true,
                text: fallback.to_string(),
            };
        };
        let Some(need_confirm) = value.get("need_confirm").and_then(|v| v.as_bool()) else {
            return ApprovalVerdict {
                need_confirm: true,
                text: fallback.to_string(),
            };
        };
        if !need_confirm {
            return ApprovalVerdict {
                need_confirm: false,
                text: String::new(),
            };
        }
        let looks_like_code = |s: &str| {
            s.contains('{')
                || s.contains('}')
                || s.contains("erika.")
                || s.contains("anime.")
                || s.contains("sync.")
                || s.contains("downloads.")
        };
        let summary = value
            .get("summary")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !looks_like_code(s))
            .unwrap_or(fallback);
        let reason = value
            .get("reason")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && !looks_like_code(s));
        let text = match reason {
            Some(reason) if reason != summary => format!("{summary}\n{reason}"),
            _ => summary.to_string(),
        };
        ApprovalVerdict {
            need_confirm: true,
            text,
        }
    }

    fn start_approval_review(
        id: u64,
        user_prompt: &str,
        action: &Action,
        fallback: &str,
        sink: impl Fn(Update) + Send + Sync + 'static,
    ) -> Option<agent::RunHandle> {
        if agent::settings()
            .load()
            .is_ok_and(|view| view.provider.is_cli())
        {
            return None;
        }
        let reviewer = agent::current().ok()?.with_permissions(
            agent::CliPolicy::allow_only(std::iter::empty::<&str>()),
            |_: &Action| Decision::Deny,
        );
        let action_detail = match action {
            Action::Command { target, params, .. } => format!(
                "操作说明：{fallback}\n内部动作参考：{target}（参数：{params}）"
            ),
            _ => format!("操作说明：{fallback}"),
        };
        let prompt = format!(
            "你是 Erika 应用的操作确认审核助手。严禁调用任何工具，只输出一个 JSON 对象，不要输出任何额外解释。\n\
             \n\
             背景：Erika 是沙箱化应用，普通操作默认自动执行；只有当操作可能覆写或清空云端已有数据（如覆盖 Bangumi 评分/短评、批量改分集、WebDAV 云同步覆写、发公开弹幕）、退出账号、删除本地文件或装卸插件时，才需要判断是否弹窗请用户确认。\n\
             \n\
             判断规则：\n\
             1. 若用户本轮原话已经明确、具体地要求执行该操作，且改动范围完全符合用户意图、没有意外清空/覆写其他云端数据或高风险删除 → need_confirm 设为 false。\n\
             2. 若可能覆写或清空云端已有重要数据（例如清空短评、覆盖已有备份、批量更改、退出账号、删除文件、装卸插件），或用户本轮并未明确要求执行该云端改动 → need_confirm 设为 true。\n\
             3. 当 need_confirm 为 true 时，用自然、简洁的简体中文填写 summary（告诉普通用户即将做什么）和 reason（一句话说明风险/覆写影响）。严禁在 summary 或 reason 中出现任何英文命令名（如 erika.xxx / anime.xxx / sync.xxx）或 JSON 花括号。\n\
             \n\
             输出格式：\n\
             {{\"need_confirm\": true或false, \"summary\": \"给用户看的简明中文说明\", \"reason\": \"需要确认的原因，不需要确认时留空\"}}\n\
             \n\
             用户本轮原话：{user_prompt}\n\
             {action_detail}"
        );
        let fallback_owned = fallback.to_string();
        let sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sent_cb = sent.clone();
        Some(reviewer.start(prompt, move |event| match event {
            Event::Completed { text } => {
                if !sent_cb.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    sink(Update::ApprovalReview {
                        id,
                        raw: Some(text),
                        fallback: fallback_owned.clone(),
                    });
                }
            }
            Event::Failed { .. } | Event::Cancelled => {
                if !sent_cb.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    sink(Update::ApprovalReview {
                        id,
                        raw: None,
                        fallback: fallback_owned.clone(),
                    });
                }
            }
            _ => {}
        }))
    }
    use bern::agent::{self, Action, Decision, Draft, Event, KeyChange, Provider};

    fn to_provider(kind: &super::ChatProvider) -> Provider {
        match kind {
            super::ChatProvider::Api => Provider::Api,
            super::ChatProvider::Agy => Provider::Agy,
            super::ChatProvider::Claude => Provider::Claude,
            super::ChatProvider::Codex => Provider::Codex,
            super::ChatProvider::CustomCli => Provider::CustomCli,
        }
    }

    fn from_provider(provider: Provider) -> super::ChatProvider {
        match provider {
            Provider::Api => super::ChatProvider::Api,
            Provider::Agy => super::ChatProvider::Agy,
            Provider::Claude => super::ChatProvider::Claude,
            Provider::Codex => super::ChatProvider::Codex,
            Provider::CustomCli => super::ChatProvider::CustomCli,
        }
    }
    enum Update {
        Agent(Event),
        Command(String, String),
        ApprovalReview {
            id: u64,
            raw: Option<String>,
            fallback: String,
        },
    }

    fn start_turn(
        mut agent: agent::Agent,
        session: agent::Session,
        skills: Option<Arc<agent::Skills>>,
        prompt: &str,
        context: &str,
        plugin_tools_hint: Option<&str>,
        sink: impl Fn(Update) + Send + Sync + 'static,
    ) -> agent::RunHandle {
        let sink = Arc::new(sink);
        let observe = sink.clone();
        if let Some(skills) = skills {
            agent = agent
                .with_automatic_skill_learning(skills)
                .with_skill_commands(|call| {
                    use agent::SkillStep;
                    let payload = match call.target.as_str() {
                        "library.catalog_bind" | "library.catalog_bind_danmaku" => "bindings",
                        "library.catalog_map_provider" => "mappings",
                        "library.catalog_undo" => return SkillStep::Discard,
                        // Queued work has not finished yet.
                        "library.catalog_fetch" | "library.catalog_resolve" => {
                            return SkillStep::Ignore;
                        }
                        _ => return SkillStep::Default,
                    };
                    match (
                        call.params.get(payload),
                        call.params.get("preview").and_then(|v| v.as_bool()),
                    ) {
                        (Some(data), Some(true)) => SkillStep::Preview(data),
                        (Some(data), Some(false)) => SkillStep::Commit(data),
                        _ => SkillStep::Ignore,
                    }
                });
        }
        let agent = agent.with_permissions(cli_policy(), move |action: &Action| {
                let decision = permission(action);
                if decision != Decision::Deny
                    && let Action::Command { target, params, .. } = action
                    && target != "help"
                {
                    observe(Update::Command(
                        target.clone(),
                        params.to_string().chars().take(512).collect(),
                    ));
                }
                decision
            },
        );
        let page_context: String = context.chars().take(256).collect();
        let mut parts = Vec::new();
        if !page_context.is_empty() {
            parts.push(format!("当前 Erika 页面（供参考）：{page_context}"));
        }
        if let Some(hint) = plugin_tools_hint.filter(|s| !s.trim().is_empty()) {
            parts.push(hint.to_string());
        }
        let context = parts.join("\n\n");
        agent.start_in_with_context(session, prompt, &context, move |event| {
            sink(Update::Agent(event))
        })
    }

    // Groups and their lines are append-only until the runtime is replaced.
    // A streaming update can still target a line before the latest citation.
    type LineIndex = (usize, usize);

    fn thread_title(text: &str) -> String {
        text.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(56)
            .collect()
    }

    fn push_line(chat: &mut ChatState, line: ChatLine) -> LineIndex {
        let thinking = match line.kind {
            ChatRole::Tool | ChatRole::Source | ChatRole::Reasoning => true,
            // Older transcripts also use Status for notices that must stay visible.
            ChatRole::Status => matches!(
                line.title.as_str(),
                "计划" | "子任务完成" | "子任务结束" | "上下文摘要"
            ),
            _ => false,
        };
        if !thinking || !chat.groups.last().is_some_and(|group| group.thinking) {
            if let Some(previous) = chat.groups.last_mut() {
                previous.activity = ChatActivity::Idle;
            }
            chat.last_id = line.id;
            chat.groups.push(ChatGroup {
                id: line.id,
                thinking,
                expanded: false,
                activity: ChatActivity::Idle,
                lines: Vec::new(),
            });
        }
        let index = chat.groups.len() - 1;
        let group = &mut chat.groups[index];
        if group.lines.is_empty() || group.expanded {
            chat.scroll_tick += 1;
        }
        group.lines.push(line);
        chat.empty = false;
        (index, group.lines.len() - 1)
    }

    #[derive(Default)]
    pub(crate) struct Runtime {
        events: std::sync::Arc<std::sync::Mutex<Vec<Update>>>,
        session: agent::Session,
        run: Option<agent::RunHandle>,
        test: Option<agent::Cancel>,
        approval_id: Option<u64>,
        approval_review: Option<agent::RunHandle>,
        last_prompt: String,
        reply: Option<LineIndex>,
        reasoning: Option<LineIndex>,
        needs_save: bool,
        unsaved: bool,
        dirty_markdown: std::collections::BTreeSet<LineIndex>,
        web_calls: std::collections::BTreeMap<String, LineIndex>,
        cited: std::collections::BTreeSet<String>,
    }

    fn error(e: agent::Error) -> CommandError {
        CommandError::new(e.code, e.message)
    }
    impl ErikaEngine {
        pub(crate) fn refresh_profile(&mut self) {
            if let Ok(view) = agent::settings().load() {
                self.state.chat.provider = from_provider(view.provider);
                self.state.chat.cli_supported = view.cli_supported;
                self.state.chat.endpoint = view.base_url;
                self.state.chat.model = view.model;
                self.state.chat.cli_command = view.cli_command;
                self.state.chat.has_key = view.has_key;
                if view.cli_supported {
                    self.state.chat.detected_agy =
                        agent::detect_cli(Provider::Agy).unwrap_or_default();
                    self.state.chat.detected_claude =
                        agent::detect_cli(Provider::Claude).unwrap_or_default();
                    self.state.chat.detected_codex =
                        agent::detect_cli(Provider::Codex).unwrap_or_default();
                }
                self.state.chat.profile_rev += 1;
            }
        }
        fn draft(
            &self,
            provider: super::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<Draft, CommandError> {
            let current = agent::settings().load().map_err(error)?;
            let provider = to_provider(&provider);
            let endpoint = if endpoint.trim().is_empty() {
                current.base_url
            } else {
                endpoint
            };
            let key = if !key.is_empty() {
                KeyChange::Replace(key)
            } else if current.has_key {
                KeyChange::Keep
            } else {
                KeyChange::Clear
            };
            Ok(Draft {
                provider,
                base_url: endpoint,
                model: if !provider.is_cli() && model.trim().is_empty() {
                    current.model
                } else {
                    model
                },
                cli_command,
                key,
            })
        }
        pub(super) fn save_settings(
            &mut self,
            provider: super::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError> {
            let draft = self.draft(provider, endpoint, model, cli_command, key)?;
            let previous = (
                self.state.chat.provider.clone(),
                self.state.chat.endpoint.clone(),
                self.state.chat.cli_command.clone(),
            );
            agent::settings().save(&draft).map_err(error)?;
            self.refresh_profile();
            if (
                self.state.chat.provider.clone(),
                self.state.chat.endpoint.clone(),
                self.state.chat.cli_command.clone(),
            ) != previous
            {
                self.assistant_new_chat()?;
            }
            self.state.chat.saved += 1;
            self.state.chat.notice = "配置已保存".into();
            Ok(())
        }
        pub(super) fn test_settings(
            &mut self,
            provider: super::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError> {
            let draft = self.draft(provider, endpoint, model, cli_command, key)?;
            let sink = self.sink();
            self.state.chat.busy = true;
            self.state.chat.notice = "正在测试连接…".into();
            self.chat.test = Some(agent::settings().test_draft(draft, move |result| {
                sink(Update::Agent(match result {
                    Ok(()) => Event::Completed {
                        text: "连接成功".into(),
                    },
                    Err(e) if e.code == "cancelled" => Event::Cancelled,
                    Err(error) => Event::Failed { error },
                }))
            }));
            Ok(())
        }
        pub(super) fn delete_key(&mut self) -> Result<(), CommandError> {
            agent::settings()
                .save(&Draft {
                    provider: to_provider(&self.state.chat.provider),
                    base_url: self.state.chat.endpoint.clone(),
                    model: self.state.chat.model.clone(),
                    cli_command: self.state.chat.cli_command.clone(),
                    key: KeyChange::Clear,
                })
                .map_err(error)?;
            self.refresh_profile();
            self.state.chat.saved += 1;
            self.state.chat.notice = "已清除密钥".into();
            Ok(())
        }
        pub(super) fn start_chat(
            &mut self,
            prompt: String,
            context: String,
        ) -> Result<(), CommandError> {
            let prompt = prompt.trim();
            if prompt.is_empty() {
                return Ok(());
            }
            let mut agent = agent::current().map_err(error)?.with_deepseek_web_api();
            if self.peers.is_bridge_enabled() {
                agent = agent.with_peers(Arc::clone(&self.peers.registry));
            }
            let plugin_tools_hint = self.plugin_tools_context_hint();
            if self.state.chat.thread_id.is_empty() {
                self.state.chat.thread_id = uuid::Uuid::new_v4().to_string();
            }
            self.state.chat.notice.clear();
            self.state.chat.sent += 1;
            self.state.chat.busy = true;
            self.state.chat.chatting = true;
            self.line(ChatRole::User, "", prompt);
            if let Err(e) = self.save_thread(true) {
                self.state.chat.notice = e.message;
            }
            self.chat.reply = None;
            self.chat.reasoning = None;
            self.chat.last_prompt = prompt.to_string();
            if let Some(review) = self.chat.approval_review.take() {
                review.cancel();
            }
            self.chat.run = Some(start_turn(
                agent,
                self.chat.session.clone(),
                agent::Skills::application().ok().map(Arc::new),
                prompt,
                &context,
                plugin_tools_hint.as_deref(),
                self.sink(),
            ));
            Ok(())
        }
        pub(super) fn stop_chat(&mut self) {
            if let Some(h) = &self.chat.run {
                h.cancel();
            }
            if let Some(h) = self.chat.approval_review.take() {
                h.cancel();
            }
            if let Some(h) = &self.chat.test {
                h.cancel();
            }
        }
        pub(super) fn respond(&mut self, allow: bool) -> Result<(), CommandError> {
            if let Some(h) = self.chat.approval_review.take() {
                h.cancel();
            }
            let ok = self
                .chat
                .approval_id
                .take()
                .zip(self.chat.run.as_ref())
                .is_some_and(|(id, r)| r.respond(id, allow));
            self.state.chat.approval = false;
            self.state.chat.approval_text.clear();
            if ok {
                self.state.chat.notice.clear();
                self.activity(ChatActivity::Thinking);
                Ok(())
            } else {
                Err(CommandError::new("approval_expired", "请求已结束"))
            }
        }
        fn finish(&mut self) {
            self.chat.needs_save |= self.state.chat.chatting;
            self.state.chat.busy = false;
            self.state.chat.chatting = false;
            self.state.chat.approval = false;
            self.state.chat.approval_text.clear();
            self.chat.run = None;
            if let Some(h) = self.chat.approval_review.take() {
                h.cancel();
            }
            self.chat.test = None;
            self.chat.approval_id = None;
            self.chat.reply = None;
            self.chat.reasoning = None;
            self.activity(ChatActivity::Idle);
        }
        fn activity(&mut self, activity: ChatActivity) -> bool {
            if let Some(group) = self.state.chat.groups.last_mut().filter(|g| g.thinking) {
                group.activity = activity;
                true
            } else {
                false
            }
        }
        fn append_delta(
            &mut self,
            index: Option<LineIndex>,
            kind: ChatRole,
            text: String,
        ) -> Option<LineIndex> {
            if text.is_empty() {
                return index;
            }
            self.state.chat.notice.clear();
            let index = if let Some((group, line)) = index {
                let row = &mut self.state.chat.groups[group];
                row.lines[line].text.push_str(&text);
                if !row.thinking || row.expanded {
                    self.state.chat.scroll_tick += 1;
                }
                (group, line)
            } else {
                self.line(kind, "", text)
            };
            self.chat.dirty_markdown.insert(index);
            Some(index)
        }

        pub(super) fn handle(&mut self, e: Event) {
            match e {
                Event::Thinking { .. } => {
                    self.chat.web_calls.clear();
                    self.chat.cited.clear();
                    self.chat.reply = None;
                    self.chat.reasoning = None;
                    if self.activity(ChatActivity::Thinking) {
                        self.state.chat.notice.clear();
                    } else {
                        self.state.chat.notice = "思考中…".into();
                    }
                }
                Event::ReasoningStepDone => self.chat.reasoning = None,
                Event::WebToolProgress {
                    id,
                    action,
                    detail,
                    status,
                } => {
                    let (name, activity) = match action.as_str() {
                        "search" => ("联网搜索", ChatActivity::Searching),
                        "find_in_page" => ("页内查找", ChatActivity::Finding),
                        _ => ("阅读网页", ChatActivity::Reading),
                    };
                    let title = match status.as_str() {
                        "failed" => format!("{name}失败"),
                        "running" => format!("{name}中…"),
                        _ => name.into(),
                    };
                    if let Some(&(group, line)) = self.chat.web_calls.get(&id) {
                        let row = &mut self.state.chat.groups[group].lines[line];
                        row.title = title;
                        if !detail.is_empty() {
                            row.text = detail;
                        }
                    } else {
                        let index = self.line(ChatRole::Tool, title, detail);
                        self.chat.web_calls.insert(id, index);
                    }
                    self.activity(if status == "running" {
                        activity
                    } else {
                        ChatActivity::Idle
                    });
                    self.state.chat.notice.clear();
                }
                Event::WebSource { title, url } | Event::UrlCitation { title, url, .. } => {
                    if self.chat.cited.insert(url.clone()) {
                        self.line(ChatRole::Source, "来源", format!("{title} · {url}"));
                    }
                }
                Event::ReasoningDelta { text } => {
                    self.chat.reasoning =
                        self.append_delta(self.chat.reasoning, ChatRole::Reasoning, text);
                    self.activity(ChatActivity::Thinking);
                }
                Event::TextDelta { text } => {
                    self.chat.reply = self.append_delta(self.chat.reply, ChatRole::Assistant, text);
                }
                Event::ToolStarted { name } => {
                    if self.activity(ChatActivity::Running) {
                        self.state.chat.notice.clear();
                    } else {
                        self.state.chat.notice = format!("执行 {name}…");
                    }
                }
                Event::ToolFinished { name, ok } => {
                    self.state.chat.approval = false;
                    self.chat.approval_id = None;
                    if let Some(h) = self.chat.approval_review.take() {
                        h.cancel();
                    }
                    self.activity(ChatActivity::Idle);
                    self.state.chat.notice.clear();
                    if ok && name == "exec_cli" {
                        return;
                    }
                    // Intermediate tool errors are returned to the model for recovery;
                    // keep them inside the collapsible thinking trace instead of breaking
                    // out as top-level conversation errors.
                    self.line(
                        ChatRole::Tool,
                        name,
                        if ok { "执行完成" } else { "执行未成功" },
                    );
                }
                Event::PlanChanged { plan } => {
                    self.line(
                        ChatRole::Status,
                        "计划",
                        plan.steps
                            .iter()
                            .enumerate()
                            .map(|(i, s)| {
                                format!("{} {s}", if i < plan.completed { "✓" } else { "·" })
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
                Event::SubtaskStarted { goal } => {
                    self.line(ChatRole::Tool, "delegate_task", goal);
                }
                Event::SubtaskFinished { goal, ok } => {
                    self.line(
                        ChatRole::Status,
                        if ok {
                            "子任务完成"
                        } else {
                            "子任务结束"
                        },
                        goal,
                    );
                }
                Event::ContextCompacted { messages } => {
                    self.line(ChatRole::Status, "上下文摘要", format!("{messages} 条消息"));
                }
                Event::AwaitingApproval { id, action } => {
                    self.activity(ChatActivity::Idle);
                    self.chat.approval_id = Some(id);
                    if let Some(previous) = self.chat.approval_review.take() {
                        previous.cancel();
                    }
                    let fallback = describe_approval(&action);
                    if let Some(handle) = start_approval_review(
                        id,
                        &self.chat.last_prompt,
                        &action,
                        &fallback,
                        self.sink(),
                    ) {
                        self.state.chat.approval = false;
                        self.state.chat.approval_text.clear();
                        self.state.chat.notice = "正在评估云端操作风险…".into();
                        self.chat.approval_review = Some(handle);
                    } else {
                        self.state.chat.approval = true;
                        self.state.chat.approval_text = fallback;
                        self.state.chat.notice = "等待确认".into();
                    }
                }
                Event::PluginInstallRequested { id } => {
                    self.state.chat.notice = format!("正在检查插件 {id}")
                }
                Event::PluginsChanged => {
                    self.line(ChatRole::Status, "插件清单已更新", "");
                }
                // Learning is private bookkeeping, not part of the saved conversation.
                Event::SkillRemembered { .. }
                | Event::SkillForgotten { .. }
                | Event::SkillLearningSkipped { .. } => {}
                Event::Completed { text } => {
                    if self.chat.test.is_some() {
                        self.state.chat.notice = text;
                    } else {
                        if let Some((group, line)) = self.chat.reply {
                            let row = &mut self.state.chat.groups[group].lines[line];
                            if row.text != text {
                                row.text = text;
                                self.chat.dirty_markdown.insert((group, line));
                            }
                        } else if !text.is_empty() {
                            let index = self.line(ChatRole::Assistant, "", text);
                            self.chat.dirty_markdown.insert(index);
                        }
                        self.state.chat.notice.clear();
                    }
                    self.finish();
                }
                Event::Failed { error } => {
                    let msg = match error.code.as_str() {
                        "authentication" => "API 鉴权失败，请在 API 设置中检查密钥。".into(),
                        "insufficient_balance" => "API 账户余额不足，请检查服务商账单或额度。".into(),
                        "model_or_endpoint" | "settings_required" => {
                            "请在 API 设置中检查模型和地址。".into()
                        }
                        "rate_limited" => "请求过于频繁，服务商已限流，请稍后重试。".into(),
                        "step_timeout" => "模型长时间未返回响应，请求已超时，请重试。".into(),
                        "max_steps" => "本轮执行步骤过多，已自动停止，可以让我继续。".into(),
                        "response_limit" => "单次模型响应超出大小限制，请拆分问题后重试。".into(),
                        "network" => "无法连接到模型服务商，请检查网络或代理设置后重试。".into(),
                        "session_endpoint_changed" => {
                            "模型服务地址已更改，请新建对话后再继续。".into()
                        }
                        _ => error.to_string(),
                    };
                    if self.state.chat.chatting {
                        self.line(ChatRole::Error, "请求失败", &msg);
                    }
                    self.state.chat.notice = msg;
                    self.finish();
                }
                Event::Cancelled => {
                    if self.state.chat.chatting {
                        self.line(ChatRole::Status, "已停止", "");
                    }
                    self.state.chat.notice = "已停止".into();
                    self.finish();
                }
            }
        }
    }

    impl ErikaEngine {
        fn sink(&self) -> impl Fn(Update) + Send + Sync + 'static {
            let queue = self.chat.events.clone();
            let wake = bern::wake::waker();
            move |event| {
                queue.lock().unwrap().push(event);
                if let Some(w) = &wake {
                    w.wake();
                }
            }
        }
        pub(crate) fn set_assistant_enabled(&mut self, enabled: bool) {
            if enabled {
                self.restore_chat_history();
                self.refresh_profile();
                return;
            }
            self.stop_chat();
            self.chat.events.lock().unwrap().clear();
            if self.state.chat.busy || self.state.chat.chatting || self.state.chat.approval {
                self.finish();
            }
            self.chat.needs_save = false;
            self.state.chat.notice.clear();
        }
        pub(crate) fn chat_wake(&mut self) {
            if !self.state.chat.enabled {
                self.chat.events.lock().unwrap().clear();
                return;
            }
            if self.state.chat.profile_rev == 0 {
                self.refresh_profile();
            }
            let events = std::mem::take(&mut *self.chat.events.lock().unwrap());
            for update in events {
                match update {
                    Update::Agent(event) => self.handle(event),
                    Update::Command(name, params) => {
                        self.line(ChatRole::Tool, name, params);
                        self.activity(ChatActivity::Running);
                        self.state.chat.notice.clear();
                    }
                    Update::ApprovalReview { id, raw, fallback } => {
                        self.chat.approval_review = None;
                        if self.chat.approval_id != Some(id) {
                            continue;
                        }
                        let verdict = parse_approval_review(raw.as_deref(), &fallback);
                        if verdict.need_confirm {
                            self.state.chat.approval = true;
                            self.state.chat.approval_text = verdict.text;
                            self.state.chat.notice = "等待确认".into();
                        } else {
                            let _ = self.respond(true);
                        }
                    }
                }
            }
            for (group, line) in std::mem::take(&mut self.chat.dirty_markdown) {
                let row = &mut self.state.chat.groups[group].lines[line];
                row.blocks = crate::markdown::chat_blocks(&row.text);
            }
            if self.chat.needs_save && !self.state.chat.busy {
                match self.save_thread(false) {
                    Ok(()) => self.chat.unsaved = false,
                    Err(e) => {
                        self.state.chat.notice = e.message;
                        self.chat.unsaved = true;
                    }
                }
                self.chat.needs_save = false;
            }
        }
        fn line(
            &mut self,
            kind: ChatRole,
            title: impl Into<String>,
            text: impl Into<String>,
        ) -> LineIndex {
            let chat = &mut self.state.chat;
            let id = chat
                .groups
                .last()
                .and_then(|g| g.lines.last())
                .map_or(1, |r| r.id + 1);
            push_line(
                chat,
                ChatLine {
                    id,
                    blocks: Vec::new(),
                    kind,
                    title: title.into(),
                    text: text.into(),
                },
            )
        }
        fn require_enabled(&self) -> Result<(), CommandError> {
            if self.state.chat.enabled {
                Ok(())
            } else {
                Err(CommandError::new("disabled", "助手已关闭"))
            }
        }
        fn available(&self) -> Result<(), CommandError> {
            self.require_enabled()?;
            if self.state.chat.busy {
                Err(CommandError::new("busy", "请先停止当前任务"))
            } else {
                Ok(())
            }
        }
    }
    impl ErikaEngine {
        pub(crate) fn assistant_ask(
            &mut self,
            prompt: String,
            context: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            let result = self.start_chat(prompt, context);
            if let Err(e) = &result {
                self.state.chat.notice = e.message.clone();
            }
            result
        }
        pub(crate) fn assistant_cancel(&mut self) -> Result<(), CommandError> {
            self.require_enabled()?;
            self.stop_chat();
            Ok(())
        }
        pub(crate) fn assistant_save(
            &mut self,
            provider: super::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            let result = self.save_settings(provider, endpoint, model, cli_command, key);
            if let Err(e) = &result {
                self.state.chat.notice = e.message.clone();
            }
            result
        }
        pub(crate) fn assistant_test(
            &mut self,
            provider: super::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            self.test_settings(provider, endpoint, model, cli_command, key)
        }
        pub(crate) fn assistant_clear_key(&mut self) -> Result<(), CommandError> {
            self.available()?;
            self.delete_key()
        }
        pub(crate) fn assistant_approve(&mut self, allow: bool) -> Result<(), CommandError> {
            self.require_enabled()?;
            self.respond(allow)
        }
        pub(crate) fn assistant_set_reasoning_open(
            &mut self,
            id: i64,
            expanded: bool,
        ) -> Result<(), CommandError> {
            self.require_enabled()?;
            let row = self
                .state
                .chat
                .groups
                .iter_mut()
                .find(|row| row.id == id && row.thinking)
                .ok_or_else(|| CommandError::new("unknown_line", "Thinking section not found"))?;
            row.expanded = expanded;
            Ok(())
        }
        fn save_thread(&mut self, interrupted: bool) -> Result<(), CommandError> {
            let chat = &mut self.state.chat;
            let rows = chat.groups.iter().flat_map(|group| &group.lines);
            let first = rows.clone().find(|r| matches!(r.kind, ChatRole::User));
            let Some(first) = first else { return Ok(()) };
            let title = chat
                .threads
                .iter()
                .find(|row| row.id == chat.thread_id)
                .map(|row| row.title.clone())
                .unwrap_or_else(|| thread_title(&first.text));
            let header = ChatThread {
                id: chat.thread_id.clone(),
                title,
                updated: web_time::SystemTime::now()
                    .duration_since(web_time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64,
            };
            let lines = rows
                .map(|row| SavedLine {
                    line: row.clone(),
                    expanded: false,
                })
                .collect();
            let transcript = Transcript {
                session: self.chat.session.snapshot().map_err(error)?,
                lines,
                interrupted,
            };
            store::write(&header, &transcript)?;
            chat.threads.retain(|row| row.id != header.id);
            chat.threads.insert(0, header);
            chat.history_revision += 1;
            Ok(())
        }

        pub(crate) fn restore_chat_history(&mut self) {
            if bern::storage::application_id().is_none() {
                return;
            }
            let result = store::list().and_then(|mut threads| {
                threads.sort_by_key(|row| std::cmp::Reverse(row.updated));
                self.state.chat.threads = threads;
                self.state.chat.history_revision += 1;
                Ok(())
            });
            if let Err(e) = result {
                self.state.chat.notice = e.message;
            }
        }

        fn thread_index(&self, id: &str) -> Result<usize, CommandError> {
            self.state
                .chat
                .threads
                .iter()
                .position(|row| row.id == id)
                .ok_or_else(|| CommandError::new("unknown_thread", "未找到这段对话"))
        }

        pub(crate) fn assistant_rename_thread(
            &mut self,
            id: String,
            title: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            let index = self.thread_index(&id)?;
            let mut header = self.state.chat.threads[index].clone();
            header.title = thread_title(&title);
            if header.title.is_empty() {
                return Err(CommandError::new("empty_title", "请输入对话标题"));
            }
            // Renaming changes only the index entry, not the activity date or live session.
            store::write(&header, &store::read(&id)?)?;
            self.state.chat.threads[index] = header;
            self.state.chat.history_revision += 1;
            Ok(())
        }

        pub(crate) fn assistant_delete_thread(&mut self, id: String) -> Result<(), CommandError> {
            self.available()?;
            let index = self.thread_index(&id)?;
            store::delete(&id)?;
            self.state.chat.threads.remove(index);
            self.state.chat.history_revision += 1;
            if self.state.chat.thread_id == id {
                // Do not let a pending save recreate the just-deleted conversation.
                self.reset_chat();
            }
            Ok(())
        }

        pub(crate) fn assistant_open_thread(&mut self, id: String) -> Result<(), CommandError> {
            self.available()?;
            if self.state.chat.thread_id == id {
                self.state.chat.opened += 1;
                self.state.chat.scroll_tick += 1;
                return Ok(());
            }
            self.thread_index(&id)?;
            let transcript = store::read(&id)?;
            self.preserve_thread()?;
            self.chat = Runtime::default();
            self.chat.session = agent::Session::restore(transcript.session);
            let chat = &mut self.state.chat;
            chat.groups.clear();
            chat.empty = true;
            chat.last_id = 0;
            for saved in transcript.lines {
                let mut row = saved.line;
                if matches!(row.kind, ChatRole::Assistant | ChatRole::Reasoning) {
                    row.blocks = crate::markdown::chat_blocks(&row.text);
                }
                push_line(chat, row);
            }
            chat.thread_id = id;
            chat.opened += 1;
            chat.notice.clear();
            chat.scroll_tick += 1;
            if transcript.interrupted {
                self.line(ChatRole::Status, "上次回复已中断", "");
            }
            Ok(())
        }

        fn preserve_thread(&mut self) -> Result<(), CommandError> {
            if self.chat.unsaved || self.chat.needs_save {
                self.save_thread(false)?;
            }
            Ok(())
        }

        pub(crate) fn assistant_new_chat(&mut self) -> Result<(), CommandError> {
            self.available()?;
            self.preserve_thread()?;
            self.reset_chat();
            Ok(())
        }

        fn reset_chat(&mut self) {
            self.chat = Runtime::default();
            self.state.chat.groups.clear();
            self.state.chat.thread_id.clear();
            self.state.chat.last_id = 0;
            self.state.chat.scroll_tick += 1;
            self.state.chat.empty = true;
            self.state.chat.notice.clear();
            self.state.chat.opened += 1;
        }
    }
    #[cfg(all(test, not(target_arch = "wasm32")))]
    mod learning_tests;

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[cfg(not(target_arch = "wasm32"))]
        #[test]
        fn history_edits_persist_without_losing_or_recreating_messages() {
            let mut engine = ErikaEngine::default();
            let first = "first".to_string();
            let second = "second".to_string();
            engine.state.chat.thread_id = first.clone();
            engine.line(ChatRole::User, "", "原始提问");
            engine.save_thread(false).unwrap();
            let updated = engine.state.chat.threads[0].updated;
            let revision = engine.state.chat.history_revision;
            engine.state.chat.busy = true;
            assert!(engine.assistant_delete_thread(first.clone()).is_err());
            assert!(
                engine
                    .assistant_rename_thread(first.clone(), "改名".into())
                    .is_err()
            );
            engine.state.chat.busy = false;
            assert!(engine.assistant_delete_thread("unknown".into()).is_err());
            assert!(
                engine
                    .assistant_rename_thread(first.clone(), "   ".into())
                    .is_err()
            );
            assert_eq!(engine.state.chat.history_revision, revision);

            engine
                .assistant_rename_thread(first.clone(), "  动画   清单  ".into())
                .unwrap();
            let saved = store::list().unwrap();
            assert_eq!(saved[0].title, "动画 清单");
            assert_eq!(saved[0].updated, updated);
            assert_eq!(engine.state.chat.history_revision, revision + 1);
            engine.line(ChatRole::Assistant, "", "回复");
            engine.save_thread(false).unwrap();
            assert_eq!(store::list().unwrap()[0].title, "动画 清单");
            engine.assistant_new_chat().unwrap();
            assert!(engine.state.chat.empty);
            engine.state.chat.thread_id = second.clone();
            engine.line(ChatRole::User, "", "另一段对话");
            engine.save_thread(false).unwrap();
            let mut restarted = ErikaEngine::default();
            restarted.restore_chat_history();
            assert!(restarted.state.chat.empty);
            assert!(restarted.state.chat.thread_id.is_empty());
            assert!(restarted.state.chat.groups.is_empty());
            if bern::storage::application_id().is_some() {
                assert_eq!(restarted.state.chat.threads.len(), 2);
            }
            engine.assistant_open_thread(first.clone()).unwrap();
            engine.assistant_delete_thread(second.clone()).unwrap();
            assert!(store::read(&second).is_err());
            assert_eq!(engine.state.chat.thread_id, first);
            assert_eq!(engine.state.chat.groups[0].lines[0].text, "原始提问");
            assert_eq!(engine.state.chat.groups[1].lines[0].text, "回复");

            engine.chat.needs_save = true;
            engine.assistant_delete_thread(first).unwrap();
            assert!(engine.state.chat.empty && engine.state.chat.groups.is_empty());
            assert!(engine.state.chat.thread_id.is_empty() && engine.state.chat.threads.is_empty());
            engine.preserve_thread().unwrap();
            assert!(store::list().unwrap().is_empty());
            std::fs::remove_dir(store::folder().unwrap()).unwrap();
        }

        #[test]
        fn web_progress_and_reasoning_share_one_collapsed_row() {
            let mut engine = ErikaEngine::default();
            let progress = |status: &str| Event::WebToolProgress {
                id: "page".into(),
                action: "read_link".into(),
                detail: "https://example.org/".into(),
                status: status.into(),
            };
            engine.handle(progress("running"));
            let id = engine.state.chat.last_id;
            let tick = engine.state.chat.scroll_tick;
            let group = &engine.state.chat.groups[0];
            assert!(group.thinking && !group.expanded);
            assert!(matches!(group.activity, ChatActivity::Reading));

            engine.handle(progress("completed"));
            engine.handle(Event::WebSource {
                title: "网页".into(),
                url: "https://example.org/".into(),
            });
            engine.handle(Event::ToolFinished {
                name: "read_web_page".into(),
                ok: true,
            });
            engine.handle(Event::ToolFinished {
                name: "describe_command".into(),
                ok: false,
            });
            engine.handle(Event::ContextCompacted { messages: 4 });
            engine.handle(Event::Thinking { step: 2 });
            engine.handle(Event::ReasoningDelta { text: "前".into() });
            let chat = &engine.state.chat;
            assert_eq!(chat.groups.len(), 1);
            assert_eq!(chat.groups[0].lines.len(), 6);
            assert_eq!(chat.groups[0].lines[0].title, "阅读网页");
            assert_eq!(chat.groups[0].lines[3].title, "describe_command");
            assert_eq!(chat.groups[0].lines[3].text, "执行未成功");
            assert_eq!(chat.last_id, id);
            assert_eq!(chat.scroll_tick, tick);
            assert!(matches!(chat.groups[0].activity, ChatActivity::Thinking));

            engine.assistant_set_reasoning_open(id, true).unwrap();
            engine.handle(Event::ReasoningDelta { text: "后".into() });
            engine.handle(Event::TextDelta { text: "答".into() });
            engine.handle(Event::Completed {
                text: "答案".into(),
            });
            let chat = &engine.state.chat;
            assert_eq!(chat.groups.len(), 2);
            assert!(chat.groups[0].expanded);
            assert_eq!(chat.groups[0].lines[5].text, "前后");
            assert!(matches!(chat.groups[0].activity, ChatActivity::Idle));
            assert!(!chat.groups[1].thinking);
            assert_eq!(chat.groups[1].lines[0].text, "答案");
            assert_eq!(chat.groups[1].id, chat.last_id);
        }

        #[test]
        fn old_history_collapses_again_and_keeps_interruptions_visible() {
            let mut chat = super::super::initial();
            for (id, kind, title) in [
                (1, "User", ""),
                (2, "Reasoning", ""),
                (3, "Tool", "阅读网页"),
                (4, "Status", "上下文摘要"),
                (5, "Error", "请求失败"),
                (6, "Status", "已停止"),
            ] {
                let saved: SavedLine = serde_json::from_value(json!({
                    "id": id, "kind": kind, "title": title, "text": "示例", "expanded": true
                }))
                .unwrap();
                push_line(&mut chat, saved.line);
            }
            assert_eq!(chat.groups.len(), 4);
            assert!(!chat.groups[0].thinking);
            assert!(chat.groups[1].thinking && !chat.groups[1].expanded);
            assert_eq!(chat.groups[1].lines.len(), 3);
            assert!(!chat.groups[2].thinking && !chat.groups[3].thinking);
        }

        #[test]
        fn chat_permissions_distinguish_preview_commit_and_settings() {
            use agent::CliTargetKind;

            let policy = cli_policy();
            assert!(policy.allows_target("help", CliTargetKind::Help));
            assert!(policy.allows_target("state", CliTargetKind::State));
            assert!(policy.allows_target("anime.rate", CliTargetKind::EngineCommand));
            assert!(policy.allows_target("anime.set_status", CliTargetKind::EngineCommand));
            assert!(policy.allows_target("anime.submit_review", CliTargetKind::EngineCommand));
            assert!(policy.allows_target("anime.mark_episode", CliTargetKind::EngineCommand));
            assert!(policy.allows_target("erika.bangumi_search", CliTargetKind::EngineQuery));
            assert!(policy.allows_target("erika.bangumi_subject", CliTargetKind::EngineQuery));
            assert!(policy.allows_target(
                "erika.bangumi_update_collection",
                CliTargetKind::EngineCommand
            ));
            assert!(policy.allows_target(
                "erika.bangumi_mark_episodes",
                CliTargetKind::EngineCommand
            ));
            assert!(policy.allows_target("media.state", CliTargetKind::MediaCommand));
            assert!(policy.allows_target("ui.inspect", CliTargetKind::SessionCommand));
            assert!(policy.allows_target("window.list", CliTargetKind::SessionCommand));
            assert!(!policy.allows_target("erika.chat_approve", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("erika.chat_save", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("erika.chat_ask", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("erika.chat_history", CliTargetKind::EngineQuery));
            assert!(!policy.allows_target("erika.sign_in", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("erika.bangumi_sign_in", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("sync.set_passphrase", CliTargetKind::EngineCommand));
            assert!(!policy.allows_target("erika.remote_control", CliTargetKind::EngineCommand));
            assert!(!policy.allows_state_field("chat"));
            assert!(!policy.allows_state_field("chat.groups"));
            assert!(policy.allows_state_field("library.sources"));

            assert_eq!(
                permission(&Action::Plugin {
                    id: "example".into(),
                    operation: "install".into(),
                    details: json!({}),
                }),
                Decision::Ask
            );
            let command = |target: &str, params| Action::Command {
                target: target.into(),
                params,
                session: None,
                read_only: false,
            };
            let query = |target: &str| Action::Command {
                target: target.into(),
                params: json!({}),
                session: None,
                read_only: true,
            };
            assert_eq!(permission(&query("anime.search")), Decision::Allow);
            assert_eq!(permission(&query("erika.bangumi_search")), Decision::Allow);
            assert_eq!(permission(&query("erika.bangumi_subject")), Decision::Allow);
            assert_eq!(permission(&query("state")), Decision::Allow);
            assert_eq!(permission(&query("erika.chat_history")), Decision::Deny);
            assert_eq!(permission(&command("media.state", json!({}))), Decision::Allow);
            assert_eq!(permission(&command("ui.inspect", json!({}))), Decision::Allow);
            assert_eq!(permission(&command("window.list", json!({}))), Decision::Allow);
            assert_eq!(
                permission(&command("erika.check_bangumi_session", json!({}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&command("anime.open", json!({"id": "abc"}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&command("library.catalog_bind", json!({"preview": false}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&command("window.screenshot", json!({"output": "/tmp/a.png"}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&command("anime.rate", json!({"score": 8}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("anime.set_status", json!({"status": "Completed"}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("anime.submit_review", json!({"text": "不错"}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command(
                    "erika.bangumi_update_collection",
                    json!({"subject_id": 551918, "score": 8})
                )),
                Decision::Ask
            );
            assert_eq!(
                permission(&command(
                    "erika.bangumi_mark_episodes",
                    json!({"subject_id": 551918, "episode_ids": [1], "watched": true})
                )),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("sync.sync_now", json!({}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("downloads.delete", json!({"id": "1"}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("erika.bangumi_sign_out", json!({}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("erika.chat_approve", json!({"allow":true}))),
                Decision::Deny
            );
            assert_eq!(
                permission(&command("erika.chat_save", json!({}))),
                Decision::Deny
            );
            assert_eq!(
                permission(&command("erika.chat_future_cmd", json!({}))),
                Decision::Deny
            );
            assert_eq!(
                permission(&command("erika.sign_in", json!({}))),
                Decision::Deny
            );
            assert_eq!(
                permission(&command("erika.remote_control", json!({}))),
                Decision::Deny
            );
            // LAN peer configuration/token commands are strictly denied to AI;
            // plugin tools and paired RemotePeer actions are automatically allowed.
            for peer_cmd in [
                "erika.peer_status",
                "erika.peer_configure_server",
                "erika.peer_reveal_token",
                "erika.peer_regenerate_token",
                "erika.peer_upsert",
                "erika.peer_remove",
                "erika.peer_discover",
                "erika.peer_probe",
                "erika.peer_set_enabled",
                "erika.peer_decide_inbound",
            ] {
                assert!(!policy.allows_target(peer_cmd, CliTargetKind::EngineCommand));
                assert_eq!(permission(&command(peer_cmd, json!({}))), Decision::Deny);
            }
            assert!(policy.allows_target("erika.plugin_tools", CliTargetKind::EngineQuery));
            assert!(policy.allows_target("erika.call_plugin_tool", CliTargetKind::EngineCommand));
            assert_eq!(permission(&query("erika.plugin_tools")), Decision::Allow);
            assert_eq!(
                permission(&command("erika.call_plugin_tool", json!({"plugin_id":"p","tool":"t","args_json":"{}"}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&Action::RemotePeer {
                    peer: "desk".into(),
                    operation: "ask".into(),
                    detail: "帮我搜索新番".into(),
                    read_only: false,
                }),
                Decision::Allow
            );

            // Human-readable approval descriptions never expose raw command IDs or JSON.
            let text = describe_approval(&command(
                "erika.bangumi_update_collection",
                json!({"subject_id": 551918, "status": "collect", "score": 8, "comment": "很好看"}),
            ));
            assert!(text.contains("条目 #551918"));
            assert!(text.contains("看过"));
            assert!(text.contains("8 分"));
            assert!(!text.contains("erika."));
            assert!(!text.contains('{'));

            // Reviewer verdict parsing: auto-allow, confirm with reason, and fail-safe fallback.
            assert_eq!(
                parse_approval_review(
                    Some("```json\n{\"need_confirm\": false, \"summary\": \"\", \"reason\": \"\"}\n```"),
                    &text
                ),
                ApprovalVerdict {
                    need_confirm: false,
                    text: String::new(),
                }
            );
            let confirm = parse_approval_review(
                Some("{\"need_confirm\": true, \"summary\": \"将覆盖 Bangumi 短评\", \"reason\": \"该操作会替换云端已有评价\"}"),
                &text,
            );
            assert!(confirm.need_confirm);
            assert_eq!(confirm.text, "将覆盖 Bangumi 短评\n该操作会替换云端已有评价");
            let fallback_verdict = parse_approval_review(Some("not json"), &text);
            assert!(fallback_verdict.need_confirm);
            assert_eq!(fallback_verdict.text, text);
        }

        #[test]
        fn chat_markdown_preserves_readable_text_without_loading_model_supplied_files() {
            use erika_protocol::erika::DocKind;
            let blocks = crate::markdown::chat_blocks(
                "## 候选\n\n![海报](file:///private/example.png) [本地](file:///private) [来源](https://example.org)",
            );
            assert!(matches!(blocks[0].kind, DocKind::Heading));
            assert!(blocks.iter().all(|b| b.image.is_none()));
            let body = &blocks[1].text;
            assert!(
                body.contains("海报")
                    && body.contains("本地")
                    && body.contains("[来源](https://example.org/)")
            );
            assert!(!body.contains("file:"));
        }
    }
}
