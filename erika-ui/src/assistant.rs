//! Both presentations render the same engine state. Dismissing one only updates the window draft.
use crate::ErikaDraft;
use bern::prelude::*;
use erika_protocol::erika::{
    self, ChatActivity, ChatHistoryRow, ChatLine, ChatProvider, ChatRole, DocBlock, DocKind,
};

#[bern::session]
pub struct ChatDraft {
    pub prompt: String,
    pub provider: ChatProvider,
    pub endpoint: String,
    pub model: String,
    pub cli_command: String,
    pub key: String,
    pub api_open: bool,
    pub history_open: bool,
    pub history_query: String,
    pub renaming: String,
    pub new_title: String,
    pub deleting: String,
    pub dot_phase: i64,
}

#[component]
pub fn assistant_overlay(app: erika::Client, #[session] draft: ErikaDraft) -> impl View {
    ui! {
        BottomSheet(detents: both, drag_indicator: true) {
            assistant_chat(app: app, context: draft.assistant_context, library: false, page: false)
        } => draft.assistant_context.set("")
    }
}

/// The system positions the popover relative to the invoking control and owns dismissal.
#[component]
pub fn assistant_popover(app: erika::Client, #[content] context: String, library: bool) -> impl View {
    ui! {
        Column(width: 420, height: if window.short { 270.0 } else { 480.0 }, gap: 0) {
            assistant_chat(app: app, context: context, library: library, page: false)
        }
    }
}

#[component]
pub fn assistant_settings(app: erika::Client, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Column(width: 312, gap: 10, align: leading, tint: text.primary) {
            Watch(value: app.chat.profile_rev) => draft.provider.set(app.chat.provider)
            Watch(value: app.chat.profile_rev) => draft.endpoint.set(app.chat.endpoint)
            Watch(value: app.chat.profile_rev) => draft.model.set(app.chat.model)
            Watch(value: app.chat.profile_rev) => draft.cli_command.set(app.chat.cli_command)
            Watch(value: draft.api_open) => draft.provider.set(app.chat.provider)
            Watch(value: draft.api_open) => draft.endpoint.set(app.chat.endpoint)
            Watch(value: draft.api_open) => draft.model.set(app.chat.model)
            Watch(value: draft.api_open) => draft.cli_command.set(app.chat.cli_command)
            Text(content: tr! { "zh-Hans" => "助手设置", "en" => "Assistant settings" }, style: headline)
            if app.chat.cli_supported {
                Picker(id: provider, label: tr! { "zh-Hans" => "方式", "en" => "Backend" }, value: draft.provider, style: menu)
            }
            if draft.provider == ChatProvider::Api {
                TextInput(id: endpoint, label: tr! { "zh-Hans" => "API 地址", "en" => "API URL" }, value: draft.endpoint, prompt: tr! { "zh-Hans" => "https://api.openai.com/v1", "en" => "https://api.openai.com/v1" })
                TextInput(id: model, label: tr! { "zh-Hans" => "模型", "en" => "Model" }, value: draft.model, prompt: tr! { "zh-Hans" => "gpt-4o-mini", "en" => "gpt-4o-mini" })
                if app.chat.has_key {
                    TextInput(id: key_saved, label: tr! { "zh-Hans" => "API 密钥", "en" => "API key" }, value: draft.key, prompt: tr! { "zh-Hans" => "已保存，留空保持不变", "en" => "Saved (leave blank to keep)" }, kind: secure, clear_key: app.chat.saved)
                    Button(id: forget_key, variant: chat_action, label: tr! { "zh-Hans" => "清除已保存的密钥", "en" => "Clear saved key" }, prominence: plain, enabled: !app.chat.busy) => app.chat_clear_key()
                } else {
                    TextInput(id: key, label: tr! { "zh-Hans" => "API 密钥", "en" => "API key" }, value: draft.key, prompt: tr! { "zh-Hans" => "sk-...", "en" => "sk-..." }, kind: secure, clear_key: app.chat.saved)
                }
            } else {
                match draft.provider {
                    ChatProvider::Agy => {
                        if app.chat.detected_agy != "" {
                            TextInput(id: agy_path, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: app.chat.detected_agy)
                        } else {
                            TextInput(id: agy_path_missing, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: tr! { "zh-Hans" => "自动检测（未找到）", "en" => "Auto-detect (not found)" })
                        }
                    }
                    ChatProvider::Claude => {
                        if app.chat.detected_claude != "" {
                            TextInput(id: claude_path, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: app.chat.detected_claude)
                        } else {
                            TextInput(id: claude_path_missing, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: tr! { "zh-Hans" => "自动检测（未找到）", "en" => "Auto-detect (not found)" })
                        }
                    }
                    ChatProvider::Codex => {
                        if app.chat.detected_codex != "" {
                            TextInput(id: codex_path, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: app.chat.detected_codex)
                        } else {
                            TextInput(id: codex_path_missing, label: tr! { "zh-Hans" => "CLI 路径", "en" => "CLI path" }, value: draft.cli_command, prompt: tr! { "zh-Hans" => "自动检测（未找到）", "en" => "Auto-detect (not found)" })
                        }
                    }
                    ChatProvider::CustomCli => {
                        TextInput(id: custom_cli, label: tr! { "zh-Hans" => "CLI 命令", "en" => "CLI command" }, value: draft.cli_command, prompt: tr! { "zh-Hans" => "例如：my-agent --prompt {{prompt}}", "en" => "e.g. my-agent --prompt {{prompt}}" })
                    }
                    ChatProvider::Api => {}
                }
                TextInput(id: cli_model, label: tr! { "zh-Hans" => "模型", "en" => "Model" }, value: draft.model, prompt: tr! { "zh-Hans" => "默认模型", "en" => "Default model" })
            }
            Row(gap: 8) {
                Button(id: test, label: tr! { "zh-Hans" => "测试连接", "en" => "Test connection" }, enabled: !app.chat.busy) => app.chat_test(draft.provider, draft.endpoint, draft.model, draft.cli_command, draft.key)
                Button(id: save, label: tr! { "zh-Hans" => "保存", "en" => "Save" }, prominence: prominent, enabled: !app.chat.busy) => app.chat_save(draft.provider, draft.endpoint, draft.model, draft.cli_command, draft.key)
            }
            if app.chat.notice != "" { Text(content: app.chat.notice, style: caption) }
        }
    }
}

#[component]
pub fn assistant_chat(
    app: erika::Client,
    #[content] context: String,
    library: bool,
    page: bool,
) -> impl View {
    ui! {
        if page && window.menu_bar {
            Stack(align: top, under_bars: true) {
                assistant_chat_layers(app: app, context: context, library: library, page: true, mac_bar: true)
            }
        } else {
            assistant_chat_layers(app: app, context: context, library: library, page: page, mac_bar: false)
        }
    }
}

#[component]
pub fn assistant_chat_layers(
    app: erika::Client,
    #[content] context: String,
    library: bool,
    page: bool,
    mac_bar: bool,
    #[session] draft: ChatDraft,
) -> impl View {
    ui! {
        if page {
            Stack(align: top, tint: text.primary) {
                Watch(value: app.chat.opened) => draft.history_open.set(false)
                Watch(value: app.chat.opened) => draft.api_open.set(false)
                Watch(value: draft.history_open) => draft.history_query.set("")
                Watch(value: app.chat.thread_id) => draft.prompt.set("")
                if app.chat.empty {
                    if window.short {
                        ScrollView {
                            Column(gap: 0, align: center) {
                                Canvas(height: if mac_bar { 56 } else { 46 })
                                chat_welcome(app: app, context: context)
                            }
                        }
                    } else {
                        Column(gap: 0, align: center) {
                            Spacer
                            chat_welcome(app: app, context: context)
                            Spacer
                        }
                    }
                } else {
                    Column(gap: 0, max_width: 792, align: center) {
                        chat_body(app: app, context: context, library: library, page: true, mac_bar: mac_bar)
                    }
                }
                chat_top_bar(mac_bar: mac_bar)
                // Keep the controls above the full scroll viewport, outside the reading width.
                Column(gap: 0, padding_y: if mac_bar { 4 } else { 2 }) {
                    chat_controls(app: app, page: true, mac_bar: mac_bar)
                }
            }
        } else {
            Column(gap: 0, tint: text.primary) {
                Watch(value: app.chat.opened) => draft.history_open.set(false)
                Watch(value: app.chat.opened) => draft.api_open.set(false)
                Watch(value: draft.history_open) => draft.history_query.set("")
                Watch(value: app.chat.thread_id) => draft.prompt.set("")
                chat_controls(app: app, page: false, mac_bar: false)
                chat_body(app: app, context: context, library: library, page: false, mac_bar: false)
            }
        }
    }
}

#[component]
pub fn chat_welcome(app: erika::Client, #[content] context: String, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Column(max_width: 792, gap: 22, padding_x: 16, padding_y: 24, align: center) {
            Text(content: tr! { "zh-Hans" => "有什么可以帮你的？", "en" => "How can I help?" }, style: title2)
            chat_dock(app: app, context: context, library: false)
            Query(id: recent_chats, query: app.chat_history("", true, app.chat.history_revision), skeleton_count: 3) |recent| {
                if recent.empty {
                    if build.modules.library && app.features.library {
                        Button(id: suggest_match, variant: chat_action, label: tr! { "zh-Hans" => "看看哪些文件还没匹配", "en" => "Find unmatched files" }, prominence: plain) => draft.prompt.set("帮我看看媒体库里哪些文件还没匹配，先给我看候选。")
                    }
                } else {
                    Column(gap: 2, padding_x: 6, align: leading) {
                        Row(gap: 8, padding_x: 8, padding_y: 4, align: center) {
                            Text(content: tr! { "zh-Hans" => "最近对话", "en" => "Recent conversations" }, style: headline)
                            Spacer
                            Button(id: all_chats, label: tr! { "zh-Hans" => "查看全部", "en" => "View all" }, variant: more_link, prominence: plain) => draft.history_open.set(true)
                        }
                        ForEach(items: recent.rows, key: id) |thread| {
                            Button(id: recent_thread, label: thread.title, variant: row, width: fill, enabled: !app.chat.busy) {
                                Row(gap: 10, padding_x: 4, padding_y: 5, align: center) {
                                    Label(title: tr! { "zh-Hans" => "对话", "en" => "Conversation" }, icon: "text.bubble", display: icon)
                                    Text(content: thread.title, lines: 1)
                                    Spacer
                                    Text(content: thread.day, style: caption, emphasis: secondary, lines: 1)
                                }
                            } => app.chat_open_thread(thread.id)
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn chat_history_panel(app: erika::Client, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Column(width: if window.compact || (window.short && window.touch) { 262 } else { 322 }, gap: 10, align: leading, tint: text.primary) {
            Text(content: tr! { "zh-Hans" => "对话记录", "en" => "Conversations" }, style: headline)
            TextInput(id: history_search, label_hidden: true, label: tr! { "zh-Hans" => "搜索对话", "en" => "Search conversations" }, prompt: tr! { "zh-Hans" => "搜索对话标题", "en" => "Search by title" }, value: draft.history_query)
            Stack(height: if window.short { 168 } else { 304 }, align: top_leading) {
                Watch(value: draft.history_query) => draft.renaming.set("")
                Watch(value: draft.history_query) => draft.deleting.set("")
                Watch(value: app.chat.history_revision) => draft.renaming.set("")
                Watch(value: app.chat.history_revision) => draft.deleting.set("")
                Query(id: history_results, query: app.chat_history(draft.history_query, false, app.chat.history_revision)) |history| {
                    if history.empty {
                        if draft.history_query == "" {
                            Text(content: tr! { "zh-Hans" => "暂无对话记录", "en" => "No conversations yet" }, emphasis: secondary)
                        } else {
                            Text(content: tr! { "zh-Hans" => "没有匹配的对话", "en" => "No matching conversations" }, emphasis: secondary)
                        }
                    } else {
                        ScrollView {
                            Column(gap: 2, align: leading) {
                                ForEach(items: history.rows, key: id) |thread| {
                                    Column(gap: 2, align: leading) {
                                        if thread.starts_day {
                                            Row(padding_x: 6, padding_y: 6) {
                                                Text(content: thread.day, style: caption, emphasis: secondary)
                                            }
                                        }
                                        chat_history_item(app: app, thread: thread)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn chat_history_item(app: erika::Client, thread: ChatHistoryRow, #[session] draft: ChatDraft) -> impl View {
    ui! {
        if draft.renaming == thread.id {
            Column(gap: 6, padding: 6, align: leading) {
                Watch(value: thread.id) => draft.new_title.set(thread.title)
                TextInput(id: rename_title, label_hidden: true, label: tr! { "zh-Hans" => "对话标题", "en" => "Conversation title" }, value: draft.new_title) => app.chat_rename_thread(thread.id, draft.new_title)
                Row(gap: 8) {
                    Spacer
                    Button(id: cancel_rename, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }) => draft.renaming.set("")
                    Button(id: save_title, label: tr! { "zh-Hans" => "保存", "en" => "Save" }, enabled: !app.chat.busy && draft.new_title != "") => app.chat_rename_thread(thread.id, draft.new_title)
                }
            }
        } else if draft.deleting == thread.id {
            Column(gap: 6, padding: 6, align: leading) {
                Text(content: tr! { "zh-Hans" => "确定删除“{title}”吗？此操作无法撤销。", "en" => "Delete “{title}”? This cannot be undone."; title: thread.title })
                Row(gap: 8) {
                    Spacer
                    Button(id: cancel_delete, label: tr! { "zh-Hans" => "取消", "en" => "Cancel" }) => draft.deleting.set("")
                    Button(id: confirm_delete, label: tr! { "zh-Hans" => "删除", "en" => "Delete" }, role: destructive, enabled: !app.chat.busy) => app.chat_delete_thread(thread.id)
                }
            }
        } else {
            Row(gap: 4, align: center) {
                Button(id: thread, label: thread.title, variant: row, width: fill, enabled: !app.chat.busy) {
                    Row(gap: 8, padding_y: 4, align: center) {
                        if thread.id == app.chat.thread_id {
                            Label(title: tr! { "zh-Hans" => "当前对话", "en" => "Current chat" }, icon: "checkmark", display: icon)
                        }
                        Text(content: thread.title, lines: 2)
                        Spacer
                    }
                } => app.chat_open_thread(thread.id)
                Menu(id: thread_actions, style: icon, icon: "ellipsis", label: tr! { "zh-Hans" => "对话操作", "en" => "Conversation actions" }) {
                    MenuItem(id: rename_thread, icon: "square.and.pencil", label: tr! { "zh-Hans" => "重命名", "en" => "Rename" }, enabled: !app.chat.busy && draft.deleting == "") => draft.renaming.set(thread.id)
                    MenuItem(id: delete_thread, icon: "trash", label: tr! { "zh-Hans" => "删除", "en" => "Delete" }, role: destructive, enabled: !app.chat.busy && draft.renaming == "") => draft.deleting.set(thread.id)
                }
            }
        }
    }
}

#[component]
pub fn chat_top_bar(mac_bar: bool, #[session] draft: ChatDraft) -> impl View {
    ui! {
        NativeView(id: top_bar, label: tr! { "zh-Hans" => "助手顶栏", "en" => "Assistant header" }, swiftui: "chat_top_bar.swift", web: "chat_top_bar.web.js") {
            NativeValue(name: mac_bar, value: mac_bar)
            NativeAction(id: toggle_api, label: tr! { "zh-Hans" => "助手设置", "en" => "Assistant settings" }) => draft.api_open.set(!draft.api_open)
            Fallback {
                Canvas(height: if mac_bar { 88 } else { 72 }) {
                    Shape(kind: rect, corner: 0, fill: surface.canvas, fade: down, opacity: 0.92)
                }
            }
        }
    }
}

#[component]
pub fn chat_controls(
    app: erika::Client,
    page: bool,
    mac_bar: bool,
    #[session] draft: ChatDraft,
    #[session] shell: ErikaDraft,
) -> impl View {
    ui! {
        Stack(align: center) {
            Row(gap: 0, padding_x: if page { 12 } else { 4 }, align: center) {
                if mac_bar && shell.sidebar_collapsed && !window.fullscreen {
                    Stack(variant: chat_mac_clearance) {}
                }
                Row(gap: 8, align: center) {
                    IconButton(id: chat_new, label: tr! { "zh-Hans" => "新对话", "en" => "New chat" }, icon: "plus", height: 36, font_size: 17, enabled: !app.chat.busy) => app.chat_new_chat()
                    if page {
                        PopoverButton(id: history, icon: "clock.arrow.circlepath", label: tr! { "zh-Hans" => "对话记录", "en" => "Conversations" }, height: 36, font_size: 17, shape: capsule, placement: below, presented: draft.history_open) {
                            chat_history_panel(app: app)
                        }
                    }
                }
                Spacer
                PopoverButton(id: chat_api, icon: "slider.horizontal.3", label: tr! { "zh-Hans" => "助手设置", "en" => "Assistant settings" }, height: 36, font_size: 17, shape: capsule, placement: below, presented: draft.api_open) {
                    assistant_settings(app: app)
                }
            }
            Svg(source: "design/brand/erika-icon-chat.svg", static_source: "design/brand/erika-icon-export/logo/erika-logo-icon.svg", width: 46, height: 46, label: tr! { "zh-Hans" => "Erika，双击互动", "en" => "Erika, double tap to interact" })
        }
    }
}

#[component]
pub fn chat_body(app: erika::Client, #[content] context: String, library: bool, page: bool, mac_bar: bool, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Stack(align: bottom) {
            if app.chat.empty {
                ScrollView {
                    Column(gap: 12, padding: 16, align: leading) {
                        if page {
                            Canvas(height: if mac_bar { 56 } else { 40 })
                        }
                        Text(content: tr! { "zh-Hans" => "想找什么番？", "en" => "What would you like to watch?" }, style: title3)
                        Button(id: suggest_match, variant: chat_action, label: tr! { "zh-Hans" => "看看哪些文件还没匹配", "en" => "Find unmatched files" }, prominence: plain) => draft.prompt.set("帮我看看媒体库里哪些文件还没匹配，先给我看候选。")
                    }
                }
            } else {
                // Anchor conversations to the bottom so opening any history thread
                // lands on the latest reply on the very first frame.
                ScrollView(open_at: 1, scroll_to: app.chat.last_id, scroll_key: app.chat.scroll_tick, anchor: 1) {
                    Column(gap: 12, padding: 16, align: leading) {
                        if page {
                            // This inset scrolls away with the first message beneath the blurred top bar.
                            Canvas(height: if mac_bar { 56 } else { 40 })
                        }
                        ForEach(items: app.chat.groups, key: id) |group| {
                            Column(gap: 0, align: leading) {
                                if group.thinking {
                                    if group.activity != ChatActivity::Idle && !app.preferences.reduce_motion {
                                        Watch(value: group.activity) => draft.dot_phase.set(0)
                                        Timer(interval: 0.4) => draft.dot_phase.set(if draft.dot_phase == 0 { 1 } else if draft.dot_phase == 1 { 2 } else { 0 })
                                    }
                                    Disclosure(id: chat_reasoning, label: tr! {
                                        "zh-Hans" => "{activity}{dots, plural, =0 {.} =1 {..} =2 {...} other {}}",
                                        "en" => "{activity}{dots, plural, =0 {.} one {..} =2 {...} other {}}";
                                        activity: group.activity, dots: if group.activity == ChatActivity::Idle { 3 } else if app.preferences.reduce_motion { 2 } else { draft.dot_phase }
                                    }, open: group.expanded) {
                                        chat_lines(lines: group.lines, streaming: app.chat.busy && group.id == app.chat.last_id)
                                    } => app.chat_set_reasoning_open(group.id, group.expanded)
                                } else {
                                    chat_lines(lines: group.lines, streaming: app.chat.busy && group.id == app.chat.last_id)
                                }
                                if group.id == app.chat.last_id {
                                    Canvas(height: if app.chat.approval { 252.0 } else { 92.0 })
                                }
                            }
                        }
                    }
                }
            }
            Column(gap: 0, padding_x: if page { 16 } else { 4 }, padding_y: if page { 10 } else { 4 }) {
                chat_dock(app: app, context: context, library: library)
            }
        }
    }
}

#[component]
pub fn chat_lines(lines: Vec<ChatLine>, streaming: bool) -> impl View {
    ui! {
        Column(gap: 8, align: leading) {
            ForEach(items: lines, key: id) |line| {
                match line.kind {
                    ChatRole::User => { user_message(words: line.text) }
                    ChatRole::Assistant => { chat_document(blocks: line.blocks, streaming: streaming) }
                    ChatRole::Reasoning => { chat_document(blocks: line.blocks, streaming: streaming) }
                    _ => {
                        Column(gap: 3, align: leading) {
                            Text(content: line.title, style: caption2, emphasis: secondary)
                            if line.text != "" { Text(content: line.text, style: body, selectable: true) }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn chat_dock(app: erika::Client, #[content] context: String, library: bool, #[session] draft: ChatDraft) -> impl View {
    ui! {
        NativeView(id: dock, label: tr! { "zh-Hans" => "对话操作", "en" => "Conversation controls" }, swiftui: "chat_dock.swift", web: "chat_dock.web.js") {
            NativeValue(name: busy, value: app.chat.busy)
            NativeValue(name: approval, value: app.chat.approval)
            NativeValue(name: sent, value: app.chat.sent)
            NativeText(name: details, content: app.chat.approval_text)
            NativeText(name: notice, content: app.chat.notice)
            NativeText(name: source, content: context)
            NativeText(name: library_title, content: tr! { "zh-Hans" => "媒体库", "en" => "Library" })
            NativeValue(name: from_library, value: library)
            NativeText(name: heading, content: tr! { "zh-Hans" => "需要你的确认", "en" => "Approval requested" })
            NativeInput(id: message, label: tr! { "zh-Hans" => "问问 Erika…", "en" => "Ask Erika…" }, current: draft.prompt) => draft.prompt.set(draft.prompt)
            NativeAction(id: send, label: tr! { "zh-Hans" => "发送", "en" => "Send" }) => app.chat_ask(draft.prompt, if library { "媒体库" } else { context })
            NativeAction(id: stop, label: tr! { "zh-Hans" => "停止", "en" => "Stop" }) => app.chat_cancel()
            NativeAction(id: allow, label: tr! { "zh-Hans" => "允许这一次", "en" => "Allow once" }) => app.chat_approve(true)
            NativeAction(id: decline, label: tr! { "zh-Hans" => "拒绝", "en" => "Decline" }) => app.chat_approve(false)
            Fallback {
                Column(gap: 8) {
                    if app.chat.approval {
                        Stack(variant: chat_dock, align: leading) {
                            Column(gap: 4, padding_x: 14, align: leading) {
                                Stack(height: 72) { ScrollView { Text(content: app.chat.approval_text, style: body, selectable: true) } }
                                Row(gap: 8) {
                                    Button(id: approve, variant: chat_action, label: tr! { "zh-Hans" => "允许这一次", "en" => "Allow once" }) => app.chat_approve(true)
                                    Button(id: decline, variant: chat_action, label: tr! { "zh-Hans" => "拒绝", "en" => "Decline" }) => app.chat_approve(false)
                                }
                            }
                        }
                    }
                    Stack(variant: chat_dock, align: leading) {
                        Column(gap: 5, padding: 14, align: leading) {
                            if library { Text(content: tr! { "zh-Hans" => "媒体库", "en" => "Library" }, style: caption, emphasis: secondary) } else if "" != context { Text(content: context, style: caption, emphasis: secondary, lines: 1) }
                            Row(gap: 8, align: center) {
                                TextInput(id: chat_prompt, label: tr! { "zh-Hans" => "消息", "en" => "Message" }, label_hidden: true, prompt: tr! { "zh-Hans" => "问问 Erika…", "en" => "Ask Erika…" }, value: draft.prompt, clear_key: app.chat.sent) => app.chat_ask(draft.prompt, if library { "媒体库" } else { context })
                                if app.chat.busy {
                                    Button(id: chat_stop, variant: chat_action, label: tr! { "zh-Hans" => "停止", "en" => "Stop" }) => app.chat_cancel()
                                } else {
                                    Button(id: chat_send, label: tr! { "zh-Hans" => "发送", "en" => "Send" }, enabled: draft.prompt != "", prominence: prominent) => app.chat_ask(draft.prompt, if library { "媒体库" } else { context })
                                }
                            }
                            if app.chat.notice != "" { Text(content: app.chat.notice, style: caption, emphasis: secondary) }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn user_message(#[content] words: String, #[session] draft: ChatDraft) -> impl View {
    ui! {
        NativeView(id: user_bubble, label: words, swiftui: "user_bubble.swift", web: "user_bubble.web.js") {
            NativeText(name: message, content: words)
            NativeAction(id: reuse, label: tr! { "zh-Hans" => "再次编辑", "en" => "Edit again" }) => draft.prompt.set(words)
            Fallback {
                Row(gap: 8, align: top) {
                    Spacer
                    Stack(variant: chat_user, glass: true) {
                        Column(padding_x: 14, padding_y: 9) { Text(content: words, selectable: true) }
                    }
                }
            }
        }
    }
}

#[component]
pub fn chat_document(blocks: Vec<DocBlock>, streaming: bool) -> impl View {
    ui! {
        Column(gap: 10, padding_y: 4) {
            ForEach(items: blocks, key: id) |block| {
                match block.kind {
                    DocKind::Title => {
                        Text(content: block.text, style: title2, markdown: true, streaming: streaming, selectable: true)
                    }
                    DocKind::Heading => {
                        Column(gap: 0) {
                            Canvas(height: 6)
                            Text(content: block.text, style: title3, markdown: true, streaming: streaming, selectable: true)
                        }
                    }
                    DocKind::Subheading => {
                        Text(content: block.text, style: headline, markdown: true, streaming: streaming, selectable: true)
                    }
                    DocKind::Paragraph => {
                        Text(content: block.text, markdown: true, streaming: streaming, selectable: true)
                    }
                    DocKind::Item => {
                        Row(gap: 8, align: top) {
                            if block.depth > 0 {
                                Canvas(width: 16, height: 1)
                            }
                            Text(content: block.marker, emphasis: secondary)
                            Text(content: block.text, markdown: true, streaming: streaming, selectable: true)
                        }
                    }
                    DocKind::Quote => {
                        Stack(variant: document_block, align: leading) {
                            Row(gap: 0, padding: 12) {
                                Text(content: block.text, emphasis: secondary, markdown: true, streaming: streaming, selectable: true)
                            }
                        }
                    }
                    DocKind::Code => {
                        Stack(variant: document_block, align: leading) {
                            Row(gap: 0, padding: 12) {
                                Text(content: block.text, style: code, streaming: streaming, selectable: true)
                            }
                        }
                    }
                    DocKind::Rule => { Divider }
                    DocKind::Image => {
                        if let Some(picture) = block.image {
                            Image(source: picture, width: 360, fit: contain)
                        }
                    }
                    DocKind::Term => {
                        Column(gap: 2) {
                            Text(content: block.text, style: headline, markdown: true, streaming: streaming, selectable: true)
                            Text(content: block.detail, emphasis: secondary, markdown: true, streaming: streaming, selectable: true)
                        }
                    }
                }
            }
        }
    }
}
