//! The window and sheet observe the same engine-owned conversation.
use erika_protocol::erika::{ChatHistory, ChatState};
#[cfg(feature = "bern-agent")]
mod history;

pub(super) fn initial() -> ChatState {
    ChatState {
        threads: vec![],
        thread_id: String::new(),
        history_revision: 0,
        opened: 0,
        enabled: cfg!(feature = "bern-agent"),
        endpoint: String::new(),
        model: String::new(),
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
            Action::RememberSkill { .. } => Decision::Allow,
            Action::Plugin { .. } => Decision::Ask,
            _ => Decision::Deny,
        }
    }
    use bern::agent::{self, Action, Decision, Draft, Event, KeyChange};
    enum Update {
        Agent(Event),
        Command(String, String),
    }

    fn start_turn(
        mut agent: agent::Agent,
        session: agent::Session,
        skills: Option<Arc<agent::Skills>>,
        prompt: &str,
        context: &str,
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
        let agent = agent.with_permissions(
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
        let context: String = context.chars().take(256).collect();
        let context = if context.is_empty() {
            context
        } else {
            format!("当前 Erika 页面（供参考）：{context}")
        };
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
            let agent = agent::current().map_err(error)?.with_deepseek_web_api();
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
            self.chat.run = Some(start_turn(
                agent,
                self.chat.session.clone(),
                agent::Skills::application().ok().map(Arc::new),
                prompt,
                &context,
                self.sink(),
            ));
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
                    self.activity(ChatActivity::Idle);
                    self.state.chat.notice.clear();
                    if ok && name == "exec_cli" {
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
                    self.activity(ChatActivity::Idle);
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
                // Learning is private bookkeeping, not part of the saved conversation.
                Event::SkillRemembered { .. } | Event::SkillLearningSkipped { .. } => {}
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
                        self.activity(ChatActivity::Running);
                        self.state.chat.notice.clear();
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
                if let Some(row) = self.state.chat.threads.first() {
                    self.assistant_open_thread(row.id.clone())?;
                }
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
            engine.handle(Event::ContextCompacted { messages: 4 });
            engine.handle(Event::Thinking { step: 2 });
            engine.handle(Event::ReasoningDelta { text: "前".into() });
            let chat = &engine.state.chat;
            assert_eq!(chat.groups.len(), 1);
            assert_eq!(chat.groups[0].lines.len(), 5);
            assert_eq!(chat.groups[0].lines[0].title, "阅读网页");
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
            assert_eq!(chat.groups[0].lines[4].text, "前后");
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
