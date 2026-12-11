//! The window and sheet observe the same engine-owned conversation.
use erika_protocol::erika::ChatState;
#[cfg(feature = "bern-agent")]
mod history;

pub(super) fn initial() -> ChatState {
    ChatState {
        threads: vec![],
        thread_id: String::new(),
        enabled: cfg!(feature = "bern-agent"),
        endpoint: String::new(),
        model: String::new(),
        has_key: false,
        notice: String::new(),
        busy: false,
        chatting: false,
        empty: true,
        lines: vec![],
        last_id: 0,
        scroll_tick: 0,
        sent: 0,
        saved: 0,
        approval: false,
        approval_text: String::new(),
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
        pub(crate) fn assistant_save(
            &mut self,
            _endpoint: String,
            _model: String,
            _key: String,
        ) -> Result<(), CommandError> {
            disabled()
        }
        pub(crate) fn assistant_test(
            &mut self,
            _endpoint: String,
            _model: String,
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
    }
}
#[cfg(feature = "bern-agent")]
pub(super) use active::Runtime;
#[cfg(feature = "bern-agent")]
mod active {
    use super::history::{SavedLine, Transcript, store};
    use crate::ErikaEngine;
    use bern::CommandError;
    use erika_protocol::erika::{ChatLine, ChatRole, ChatThread};
    const TOOLS: &[&str] = &[
        "help",
        "anime.search",
        "library.browse",
        "library.catalog_files",
        "library.catalog_inspect",
        "library.catalog_media",
        "library.catalog_children",
        "library.catalog_search",
        "library.catalog_job",
        "library.catalog_receipt",
        "library.catalog_resolve",
        "library.catalog_fetch",
        "library.catalog_bind",
        "library.catalog_bind_danmaku",
        "library.catalog_map_provider",
        "library.catalog_undo",
    ];
    fn permission(action: &Action) -> Decision {
        match action {
            Action::WebSearch { source, .. } if source == "DeepSeek" => Decision::Allow,
            Action::Command {
                target,
                read_only,
                params,
                ..
            } if TOOLS.contains(&target.as_str()) => {
                if *read_only
                    || target == "library.catalog_fetch"
                    || (target == "library.catalog_resolve" && params["dry_run"] == true)
                    || (matches!(
                        target.as_str(),
                        "library.catalog_bind"
                            | "library.catalog_bind_danmaku"
                            | "library.catalog_map_provider"
                    ) && params["preview"] == true)
                {
                    Decision::Allow
                } else {
                    Decision::Ask
                }
            }
            Action::RememberSkill { .. } | Action::Plugin { .. } => Decision::Ask,
            _ => Decision::Deny,
        }
    }
    use bern::agent::{self, Action, Decision, Draft, Event, KeyChange};
    enum Update {
        Agent(Event),
        Command(String, String),
    }
    #[derive(Default)]
    pub(crate) struct Runtime {
        events: std::sync::Arc<std::sync::Mutex<Vec<Update>>>,
        session: agent::Session,
        run: Option<agent::RunHandle>,
        test: Option<agent::Cancel>,
        approval_id: Option<u64>,
        reply_id: Option<i64>,
        reasoning_id: Option<i64>,
        needs_save: bool,
        unsaved: bool,
        pub(super) dirty_markdown: std::collections::BTreeSet<usize>,
        web_calls: std::collections::BTreeMap<String, usize>,
        cited: std::collections::BTreeSet<String>,
    }

    fn error(e: agent::Error) -> CommandError {
        CommandError::new(e.code, e.message)
    }
    impl ErikaEngine {
        pub(super) fn refresh_profile(&mut self) {
            if let Ok(view) = agent::settings().load() {
                self.state.chat.endpoint = view.base_url;
                self.state.chat.model = view.model;
                self.state.chat.has_key = view.has_key;
            }
        }
        fn draft(
            &self,
            endpoint: String,
            model: String,
            key: String,
        ) -> Result<Draft, CommandError> {
            let current = agent::settings().load().map_err(error)?;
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
                base_url: endpoint,
                model: if model.trim().is_empty() {
                    current.model
                } else {
                    model
                },
                key,
            })
        }
        pub(super) fn save_settings(
            &mut self,
            endpoint: String,
            model: String,
            key: String,
        ) -> Result<(), CommandError> {
            let draft = self.draft(endpoint, model, key)?;
            let previous = self.state.chat.endpoint.clone();
            agent::settings().save(&draft).map_err(error)?;
            self.refresh_profile();
            if self.state.chat.endpoint != previous {
                self.assistant_new_chat()?;
            }
            self.state.chat.saved += 1;
            self.state.chat.notice = "配置已保存".into();
            Ok(())
        }
        pub(super) fn test_settings(
            &mut self,
            endpoint: String,
            model: String,
            key: String,
        ) -> Result<(), CommandError> {
            let draft = self.draft(endpoint, model, key)?;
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
                    base_url: self.state.chat.endpoint.clone(),
                    model: self.state.chat.model.clone(),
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
            let observe = self.sink();
            let mut agent = agent::current()
                .map_err(error)?
                .with_deepseek_web_api()
                .with_permissions(
                    agent::CliPolicy::allow_only(TOOLS.iter().copied()),
                    move |action: &Action| {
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
            if let Ok(skills) = agent::Skills::application() {
                agent = agent.with_skill_learning(std::sync::Arc::new(skills));
            }
            let context: String = context.chars().take(256).collect();
            let input = if context.is_empty() {
                prompt.to_owned()
            } else {
                format!("当前 Erika 页面（供参考）：{}\n\n{}", context, prompt)
            };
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
            self.chat.reply_id = None;
            self.chat.reasoning_id = None;
            let sink = self.sink();
            self.chat.run = Some(agent.start_in(self.chat.session.clone(), input, move |e| {
                sink(Update::Agent(e))
            }));
            Ok(())
        }
        pub(super) fn stop_chat(&mut self) {
            if let Some(h) = &self.chat.run {
                h.cancel();
            }
            if let Some(h) = &self.chat.test {
                h.cancel();
            }
        }
        pub(super) fn respond(&mut self, allow: bool) -> Result<(), CommandError> {
            let ok = self
                .chat
                .approval_id
                .take()
                .zip(self.chat.run.as_ref())
                .is_some_and(|(id, r)| r.respond(id, allow));
            self.state.chat.approval = false;
            self.state.chat.approval_text.clear();
            if ok {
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
            self.chat.test = None;
            self.chat.approval_id = None;
            self.chat.reply_id = None;
            self.chat.reasoning_id = None;
        }
        fn append_delta(&mut self, id: Option<i64>, kind: ChatRole, text: String) -> Option<i64> {
            if text.is_empty() {
                return id;
            }
            self.state.chat.notice.clear();
            if let Some(index) =
                id.and_then(|id| self.state.chat.lines.iter().rposition(|r| r.id == id))
            {
                let row = &mut self.state.chat.lines[index];
                row.text.push_str(&text);
                self.chat.dirty_markdown.insert(index);
                if !matches!(kind, ChatRole::Reasoning) || row.expanded {
                    self.state.chat.scroll_tick += 1;
                }
                id
            } else {
                self.chat.dirty_markdown.insert(self.state.chat.lines.len());
                Some(self.line(kind, "", text))
            }
        }

        pub(super) fn handle(&mut self, e: Event) {
            match e {
                Event::Thinking { .. } => {
                    self.chat.web_calls.clear();
                    self.chat.cited.clear();
                    self.chat.reply_id = None;
                    self.chat.reasoning_id = None;
                    self.state.chat.notice = "思考中…".into();
                }
                Event::ReasoningStepDone => self.chat.reasoning_id = None,
                Event::WebToolProgress {
                    id,
                    action,
                    detail,
                    status,
                } => {
                    let name = match action.as_str() {
                        "search" => "联网搜索",
                        "find_in_page" => "页内查找",
                        _ => "阅读网页",
                    };
                    let title = match status.as_str() {
                        "failed" => format!("{name}失败"),
                        "running" => format!("{name}中…"),
                        _ => name.into(),
                    };
                    if let Some(&index) = self.chat.web_calls.get(&id) {
                        let row = &mut self.state.chat.lines[index];
                        row.title = title;
                        if !detail.is_empty() {
                            row.text = detail;
                        }
                    } else {
                        self.chat.web_calls.insert(id, self.state.chat.lines.len());
                        self.line(ChatRole::Tool, title, detail);
                    }
                    self.state.chat.notice.clear();
                }
                Event::WebSource { title, url } | Event::UrlCitation { title, url, .. } => {
                    if self.chat.cited.insert(url.clone()) {
                        self.line(ChatRole::Source, "来源", format!("{title} · {url}"));
                    }
                }
                Event::ReasoningDelta { text } => {
                    self.chat.reasoning_id =
                        self.append_delta(self.chat.reasoning_id, ChatRole::Reasoning, text);
                }
                Event::TextDelta { text } => {
                    self.chat.reply_id =
                        self.append_delta(self.chat.reply_id, ChatRole::Assistant, text);
                }
                Event::ToolStarted { name } => {
                    self.state.chat.notice = format!("执行 {name}…");
                }
                Event::ToolFinished { name, ok } => {
                    self.state.chat.approval = false;
                    self.chat.approval_id = None;
                    if ok && name == "exec_cli" {
                        self.state.chat.notice.clear();
                        return;
                    }
                    self.line(
                        if ok { ChatRole::Tool } else { ChatRole::Error },
                        name,
                        if ok {
                            "执行完成"
                        } else {
                            "工具调用失败"
                        },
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
                    self.chat.approval_id = Some(id);
                    self.state.chat.approval = true;
                    self.state.chat.approval_text = match action {
                        Action::Command { target, params, .. } => format!("{target}\n{params}"),
                        Action::RememberSkill { skill } => format!(
                            "记住技能 · {}\n{}\n{}",
                            skill.id, skill.when_to_use, skill.procedure
                        ),
                        Action::Plugin {
                            id,
                            operation,
                            details,
                        } => format!("{operation} · {id}\n{details}"),
                        Action::WebSearch { source, query } => format!("{source} · {query}"),
                    };
                    self.state.chat.notice = "等待确认".into();
                }
                Event::PluginInstallRequested { id } => {
                    self.state.chat.notice = format!("正在检查插件 {id}")
                }
                Event::PluginsChanged => {
                    self.line(ChatRole::Status, "插件清单已更新", "");
                }
                Event::SkillRemembered { id } => {
                    self.line(ChatRole::Status, "已记住技能", id);
                }
                Event::Completed { text } => {
                    if self.chat.test.is_some() {
                        self.state.chat.notice = text;
                    } else {
                        if let Some(index) = self
                            .chat
                            .reply_id
                            .and_then(|id| self.state.chat.lines.iter().rposition(|r| r.id == id))
                        {
                            if self.state.chat.lines[index].text != text {
                                self.state.chat.lines[index].text = text;
                                self.chat.dirty_markdown.insert(index);
                            }
                        } else if !text.is_empty() {
                            self.chat.dirty_markdown.insert(self.state.chat.lines.len());
                            self.line(ChatRole::Assistant, "", text);
                        }
                        self.state.chat.notice.clear();
                    }
                    self.finish();
                }
                Event::Failed { error } => {
                    let msg = match error.code.as_str() {
                        "authentication" => "API 鉴权失败，请在 API 设置中检查密钥。".into(),
                        "model_or_endpoint" | "settings_required" => {
                            "请在 API 设置中检查模型和地址。".into()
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
                _ => {}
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
        pub(crate) fn chat_wake(&mut self) {
            if self.state.chat.endpoint.is_empty() {
                self.refresh_profile();
            }
            let events = std::mem::take(&mut *self.chat.events.lock().unwrap());
            for update in events {
                match update {
                    Update::Agent(event) => self.handle(event),
                    Update::Command(name, params) => {
                        self.line(ChatRole::Tool, name, params);
                    }
                }
            }
            for index in std::mem::take(&mut self.chat.dirty_markdown) {
                let row = &mut self.state.chat.lines[index];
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
        ) -> i64 {
            self.state.chat.last_id += 1;
            self.state.chat.lines.push(ChatLine {
                id: self.state.chat.last_id,
                blocks: Vec::new(),
                expanded: false,
                kind,
                title: title.into(),
                text: text.into(),
            });
            self.state.chat.empty = false;
            self.state.chat.scroll_tick += 1;
            self.state.chat.last_id
        }
        fn available(&self) -> Result<(), CommandError> {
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
            self.stop_chat();
            Ok(())
        }
        pub(crate) fn assistant_save(
            &mut self,
            endpoint: String,
            model: String,
            key: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            let result = self.save_settings(endpoint, model, key);
            if let Err(e) = &result {
                self.state.chat.notice = e.message.clone();
            }
            result
        }
        pub(crate) fn assistant_test(
            &mut self,
            endpoint: String,
            model: String,
            key: String,
        ) -> Result<(), CommandError> {
            self.available()?;
            self.test_settings(endpoint, model, key)
        }
        pub(crate) fn assistant_clear_key(&mut self) -> Result<(), CommandError> {
            self.available()?;
            self.delete_key()
        }
        pub(crate) fn assistant_approve(&mut self, allow: bool) -> Result<(), CommandError> {
            self.respond(allow)
        }
        pub(crate) fn assistant_set_reasoning_open(
            &mut self,
            id: i64,
            expanded: bool,
        ) -> Result<(), CommandError> {
            let row = self
                .state
                .chat
                .lines
                .iter_mut()
                .find(|row| row.id == id && matches!(row.kind, ChatRole::Reasoning))
                .ok_or_else(|| CommandError::new("unknown_line", "Thinking section not found"))?;
            row.expanded = expanded;
            Ok(())
        }
        fn save_thread(&mut self, interrupted: bool) -> Result<(), CommandError> {
            let chat = &mut self.state.chat;
            let first = chat.lines.iter().find(|r| matches!(r.kind, ChatRole::User));
            let Some(first) = first else { return Ok(()) };
            let title = first
                .text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(56)
                .collect();
            let header = ChatThread {
                id: chat.thread_id.clone(),
                title,
                updated: web_time::SystemTime::now()
                    .duration_since(web_time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64,
            };
            let lines = chat.lines.iter().cloned().map(SavedLine).collect();
            let transcript = Transcript {
                session: self.chat.session.snapshot().map_err(error)?,
                lines,
                interrupted,
            };
            store::write(&header, &transcript)?;
            chat.threads.retain(|row| row.id != header.id);
            chat.threads.insert(0, header);
            Ok(())
        }

        pub(crate) fn restore_chat_history(&mut self) {
            if bern::storage::application_id().is_none() {
                return;
            }
            let result = store::list().and_then(|mut threads| {
                threads.sort_by_key(|row| std::cmp::Reverse(row.updated));
                self.state.chat.threads = threads;
                if let Some(row) = self.state.chat.threads.first() {
                    self.assistant_open_thread(row.id.clone())?;
                }
                Ok(())
            });
            if let Err(e) = result {
                self.state.chat.notice = e.message;
            }
        }

        pub(crate) fn assistant_open_thread(&mut self, id: String) -> Result<(), CommandError> {
            self.available()?;
            if self.state.chat.thread_id == id {
                return Ok(());
            }
            if !self.state.chat.threads.iter().any(|row| row.id == id) {
                return Err(CommandError::new("unknown_thread", "未找到这段对话"));
            }
            let transcript = store::read(&id)?;
            self.preserve_thread()?;
            self.chat = Runtime::default();
            self.chat.session = agent::Session::restore(transcript.session);
            let chat = &mut self.state.chat;
            chat.lines = transcript.lines.into_iter().map(|line| line.0).collect();
            for row in &mut chat.lines {
                if matches!(row.kind, ChatRole::Assistant | ChatRole::Reasoning) {
                    row.blocks = crate::markdown::chat_blocks(&row.text);
                }
            }
            chat.empty = chat.lines.is_empty();
            chat.last_id = chat.lines.last().map_or(0, |row| row.id);
            chat.thread_id = id;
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
            self.chat = Runtime::default();
            self.state.chat.lines.clear();
            self.state.chat.thread_id.clear();
            self.state.chat.last_id = 0;
            self.state.chat.scroll_tick += 1;
            self.state.chat.empty = true;
            self.state.chat.notice.clear();
            Ok(())
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[test]
        fn chat_permissions_distinguish_preview_commit_and_settings() {
            let command = |target: &str, params| Action::Command {
                target: target.into(),
                params,
                session: None,
                read_only: false,
            };
            assert_eq!(
                permission(&command("library.catalog_bind", json!({"preview": true}))),
                Decision::Allow
            );
            assert_eq!(
                permission(&command("library.catalog_bind", json!({"preview": false}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("library.catalog_resolve", json!({}))),
                Decision::Ask
            );
            assert_eq!(
                permission(&command("library.catalog_undo", json!({}))),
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
