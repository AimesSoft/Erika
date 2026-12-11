//! Both presentations render the same engine state. Dismissing one only updates the window draft.
use crate::ErikaDraft;
use crate::plugin_info::{document, document_props};
use bern::prelude::*;
use erika_protocol::erika::{self, ChatRole};

#[bern::session]
pub struct ChatDraft {
    pub prompt: String,
    pub endpoint: String,
    pub model: String,
    pub key: String,
    pub editing_api: bool,
    pub history_open: bool,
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
        Column(width: 420, height: if window.short { 340.0 } else { 480.0 }, gap: 0) {
            assistant_chat(app: app, context: context, library: library, page: false)
        }
    }
}

#[component]
pub fn assistant_settings(app: erika::Client, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Column(width: 292, gap: 10, padding: 16, align: leading) {
            Text(content: tr! { "zh-Hans" => "API 设置", "en" => "API settings" }, style: headline)
            TextInput(id: endpoint, label: tr! { "zh-Hans" => "API 地址", "en" => "API URL" }, value: draft.endpoint, prompt: app.chat.endpoint)
            TextInput(id: model, label: tr! { "zh-Hans" => "模型", "en" => "Model" }, value: draft.model, prompt: app.chat.model)
            TextInput(id: key, label: tr! { "zh-Hans" => "API 密钥", "en" => "API key" }, value: draft.key, kind: secure, clear_key: app.chat.saved)
            if app.chat.has_key {
                Button(id: forget_key, label: tr! { "zh-Hans" => "清除已保存的密钥", "en" => "Clear saved key" }, prominence: plain, enabled: !app.chat.busy) => app.chat_clear_key()
            }
            Row(gap: 8) {
                Button(id: test, label: tr! { "zh-Hans" => "测试连接", "en" => "Test connection" }, enabled: !app.chat.busy) => app.chat_test(draft.endpoint, draft.model, draft.key)
                Button(id: save, label: tr! { "zh-Hans" => "保存", "en" => "Save" }, prominence: prominent, enabled: !app.chat.busy) => app.chat_save(draft.endpoint, draft.model, draft.key)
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
        Row(gap: 0, align: top) {
            if page && !window.compact && !window.medium {
                Column(width: 208, gap: 10, padding: 12, align: leading) {
                    Text(content: tr! { "zh-Hans" => "对话记录", "en" => "Conversations" }, style: headline)
                    ScrollView { chat_thread_list(app: app) }
                }
                Divider
            }
            Stack(align: top) {
                chat_body(app: app, context: context, library: library)
                chat_controls(app: app, page: page)
            }
        }
    }
}

#[component]
pub fn chat_thread_list(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 4, align: leading) {
            ForEach(items: app.chat.threads, key: id) |thread| {
                Button(id: thread, label: thread.title, variant: row, width: fill, enabled: !app.chat.busy) {
                    Row(gap: 8, padding_x: 4, padding_y: 6, align: center) {
                        if thread.id == app.chat.thread_id {
                            Label(title: tr! { "zh-Hans" => "当前对话", "en" => "Current chat" }, icon: "checkmark", display: icon)
                        }
                        Text(content: thread.title, lines: 2)
                        Spacer
                    }
                } => app.chat_open_thread(thread.id)
            }
        }
    }
}

#[component]
pub fn chat_controls(app: erika::Client, page: bool, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Stack(align: center) {
            Row(gap: 8, padding_x: 8, align: center) {
                if page && (window.compact || window.medium) {
                    PopoverButton(id: history, icon: "clock.arrow.circlepath", label: tr! { "zh-Hans" => "对话记录", "en" => "Conversations" }, height: 36, font_size: 17, shape: capsule, presented: draft.history_open) {
                        Column(width: 230, gap: 8, align: leading) {
                            Button(id: new_thread, icon: "plus", label: tr! { "zh-Hans" => "新对话", "en" => "New chat" }, enabled: !app.chat.busy) => app.chat_new_chat()
                            Stack(height: 230) { ScrollView { chat_thread_list(app: app) } }
                        }
                    }
                } else {
                    IconButton(id: chat_new, label: tr! { "zh-Hans" => "新对话", "en" => "New chat" }, icon: "plus", height: 36, font_size: 17, enabled: !app.chat.busy) => app.chat_new_chat()
                }
                Spacer
                if draft.editing_api {
                    IconButton(id: chat_return, label: tr! { "zh-Hans" => "返回对话", "en" => "Back to chat" }, icon: "chevron.left", height: 36, font_size: 17) => draft.editing_api.set(false)
                } else {
                    IconButton(id: chat_api, label: tr! { "zh-Hans" => "API 设置", "en" => "API settings" }, icon: "slider.horizontal.3", height: 36, font_size: 17) => draft.editing_api.set(true)
                }
            }
            Svg(source: "design/brand/erika-icon-chat.svg", static_source: "design/brand/erika-icon-export/logo/erika-logo-icon.svg", width: 46, height: 46, label: tr! { "zh-Hans" => "Erika，双击互动", "en" => "Erika, double tap to interact" })
        }
    }
}

#[component]
pub fn chat_body(app: erika::Client, #[content] context: String, library: bool, #[session] draft: ChatDraft) -> impl View {
    ui! {
        Stack(align: bottom) {
            Watch(value: app.chat.thread_id) => draft.history_open.set(false)
            Watch(value: app.chat.thread_id) => draft.prompt.set("")
            if draft.editing_api {
                ScrollView {
                    Column(gap: 0) {
                        Canvas(height: 46)
                        assistant_settings(app: app)
                    }
                }
            } else {
                ScrollView(scroll_to: app.chat.last_id, scroll_key: app.chat.scroll_tick, anchor: 1) {
                    Column(gap: 12, padding: 16, align: leading) {
                        // This inset scrolls away with the first message beneath the floating controls.
                        Canvas(height: 26)
                        if app.chat.empty {
                            Text(content: tr! { "zh-Hans" => "想找什么番？", "en" => "What would you like to watch?" }, style: title3)
                            Button(id: suggest_match, label: tr! { "zh-Hans" => "看看哪些文件还没匹配", "en" => "Find unmatched files" }, prominence: plain) => draft.prompt.set("帮我看看媒体库里哪些文件还没匹配，先给我看候选。")
                        }
                        ForEach(items: app.chat.lines, key: id) |line| {
                            Column(gap: 0, align: leading) {
                                match line.kind {
                                    ChatRole::User => { user_message(words: line.text) }
                                    ChatRole::Assistant => {
                                        document(blocks: line.blocks, reading: true)
                                    }
                                    ChatRole::Reasoning => {
                                        Disclosure(id: chat_reasoning, label: tr! { "zh-Hans" => "思考过程", "en" => "Thinking" }, open: line.expanded) {
                                            document(blocks: line.blocks, reading: true)
                                        } => app.chat_set_reasoning_open(line.id, line.expanded)
                                    }
                                    _ => {
                                        Column(gap: 3, align: leading) {
                                            Text(content: line.title, style: caption2, emphasis: secondary)
                                            if line.text != "" { Text(content: line.text, style: body, selectable: true) }
                                        }
                                    }
                                }
                                if line.id == app.chat.last_id {
                                    Canvas(height: if app.chat.approval { 252.0 } else { 92.0 })
                                }
                            }
                        }
                    }
                }
                Column(gap: 0, padding_x: 12, padding_y: 10) {
                    chat_dock(app: app, context: context, library: library)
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
                                Stack(height: 72) { ScrollView { Text(content: app.chat.approval_text, style: code, selectable: true) } }
                                Row(gap: 8) {
                                    Button(id: approve, label: tr! { "zh-Hans" => "允许这一次", "en" => "Allow once" }) => app.chat_approve(true)
                                    Button(id: decline, label: tr! { "zh-Hans" => "拒绝", "en" => "Decline" }) => app.chat_approve(false)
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
                                    Button(id: chat_stop, label: tr! { "zh-Hans" => "停止", "en" => "Stop" }) => app.chat_cancel()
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
