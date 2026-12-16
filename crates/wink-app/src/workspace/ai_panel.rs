//! AI 面板：对话消息、工具步骤与输入框。

use cpui::{IconName, Style, Ui};

use wink_core::ai::MessageKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::runner::{Job, JobTag};
use crate::theme::{accent_tint, card_shadow};
use crate::ui_kit;

use super::Workspace;

/// AI 面板：对话。
pub(super) fn ai_panel(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let has_model = workspace.chat_model.is_some();
    let busy = workspace.busy();
    ui.column()
        .fill()
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.container(
                Style::row()
                    .w_fill()
                    .px(14)
                    .py(10)
                    .gap(8)
                    .items_center()
                    .bg(theme.surface)
                    .border(1, theme.border),
            )
            .children(|ui| {
                ui_kit::icon_tile(ui, IconName::Sparkle, 28.0, true);
                ui.column().gap(0).children(|ui| {
                    ui.text("AI 写作助手").font_bold().text_sm();
                    ui.text(if busy {
                        "正在思考…"
                    } else {
                        "可以读写这部作品"
                    })
                    .muted()
                    .text_sm();
                });
                ui.spacer();
                if workspace.session.is_some() {
                    let extracting = workspace
                        .session
                        .is_some_and(|id| crate::runner::is_running(JobTag::Session(id)));
                    let spec = ButtonSpec::new("提取记忆")
                        .icon(IconName::Lightbulb)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("从当前会话提取长期记忆")
                        .loading(extracting)
                        .disabled(busy || !has_model);
                    if button(ui, "memory-extract", spec)
                        && let (Some(session), Some(chat_model)) = (workspace.session, workspace.chat_model)
                    {
                        crate::runner::start(Job::ExtractMemory {
                            work: workspace.work.id,
                            session,
                            model: chat_model,
                        });
                    }
                    if button(
                        ui,
                        "session-new",
                        ButtonSpec::new("新会话")
                            .icon(IconName::Plus)
                            .look(ButtonLook::Ghost)
                            .icon_only()
                            .tooltip("开始一个新会话"),
                    ) {
                        workspace.open_session(None);
                    }
                }
                // 历史会话：开过的新会话都在这儿，随时能回去接着聊。
                let sessions = workspace.sessions();
                if !sessions.is_empty() {
                    let (_, history) = crate::button::button_response(
                        ui,
                        "session-history",
                        ButtonSpec::new("历史")
                            .icon(IconName::History)
                            .look(ButtonLook::Ghost)
                            .icon_only()
                            .tooltip("历史会话"),
                    );
                    ui.dropdown_menu(&history).children(|ui| {
                        for session in sessions.iter().take(20) {
                            let title = if session.session_title.trim().is_empty() {
                                "未命名会话"
                            } else {
                                session.session_title.as_str()
                            };
                            let current = workspace.session == Some(session.id);
                            let label = if current {
                                format!("✓ {title}")
                            } else {
                                title.to_owned()
                            };
                            if ui.menu_item(label).clicked() && !current {
                                workspace.open_session(Some(session.id));
                            }
                        }
                    });
                }
                if busy
                    && button(
                        ui,
                        "session-stop",
                        ButtonSpec::new("停止").icon(IconName::Stop).look(ButtonLook::Danger),
                    )
                    && let Some(session) = workspace.session
                {
                    crate::runner::cancel_job(JobTag::Session(session));
                }
            });
            if !has_model {
                ui.column().px(12).pt(10).children(|ui| {
                    ui.alert("还没有可用的模型。到「设置 → 供应商与模型」里添加供应商并绑定主对话。")
                        .tone(cpui::Tone::Warning);
                });
            }
            chat_panel(workspace, ui, busy);
        });
}

fn chat_panel(workspace: &mut Workspace, ui: &mut Ui<'_>, busy: bool) {
    let theme = ui.theme();
    ui.scroll().fill().px(12).py(10).gap(10).stick_to_end().children(|ui| {
        for message in &workspace.messages {
            let mine = message.message_role == "user";
            let background = if mine { accent_tint(&theme) } else { theme.background };
            ui.container(
                Style::column()
                    .w_fill()
                    .p(12)
                    .gap(6)
                    .bg(background)
                    .border(1, if mine { theme.accent.alpha(0.25) } else { theme.border })
                    .rounded(12),
            )
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    if mine {
                        ui.icon(IconName::User).size(14).text_color(theme.accent);
                    } else {
                        ui.icon(IconName::Sparkle).size(14).text_color(theme.accent);
                    }
                    let who = match (&message.speaker_name, mine) {
                        (Some(speaker), _) => speaker.clone(),
                        (None, true) => "你".to_owned(),
                        (None, false) => "AI".to_owned(),
                    };
                    ui.text(who)
                        .text_sm()
                        .font_bold()
                        .text_color(if mine { theme.accent } else { theme.foreground });
                });
                if let Some(reasoning) = message.reasoning_content.as_deref().filter(|text| !text.is_empty()) {
                    ui.text(reasoning).muted().text_sm().italic();
                }
                if !message.message_content.trim().is_empty() {
                    ui.text(&message.message_content).selectable();
                }
                if message.message_kind == MessageKind::ToolCall {
                    ui.badge("调用了工具").tone(cpui::Tone::Neutral);
                }
            });
        }
        if !workspace.steps.is_empty() || !workspace.streaming.is_empty() || !workspace.reasoning.is_empty() {
            ui.container(
                Style::column()
                    .w_fill()
                    .p(12)
                    .gap(6)
                    .bg(theme.background)
                    .border(1, theme.border)
                    .rounded(12),
            )
            .children(|ui| {
                for (tool, summary, ok) in &workspace.steps {
                    let (icon, color) = match ok {
                        None => (IconName::Loader, theme.accent),
                        Some(true) => (IconName::Check, theme.success),
                        Some(false) => (IconName::Close, theme.danger),
                    };
                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                        ui.icon(icon).size(13).text_color(color);
                        ui.text(format!("{tool} {summary}"))
                            .muted()
                            .text_sm()
                            .truncate()
                            .layout_priority(1.0);
                    });
                }
                if !workspace.reasoning.is_empty() {
                    ui.text(&workspace.reasoning).muted().text_sm().italic();
                }
                if !workspace.streaming.is_empty() {
                    ui.text(&workspace.streaming).selectable();
                } else {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.spinner();
                        ui.text("正在生成…").muted().text_sm();
                    });
                }
            });
        }
        if workspace.messages.is_empty() && workspace.streaming.is_empty() {
            empty_chat(workspace, ui);
        }
    });
    let mut submit = false;
    ui.container(
        Style::column()
            .w_fill()
            .px(12)
            .py(10)
            .gap(8)
            .bg(theme.surface)
            .border(1, theme.border),
    )
    .children(|ui| {
        let chat_input = ui
            .textarea(&mut workspace.chat_input)
            .w_fill()
            .max_rows(6)
            .placeholder("说点什么…（Enter 发送，Shift+Enter 换行）");
        submit = chat_input.submitted();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text("Enter 发送 · 可让它读写章节与设定")
                .muted()
                .text_sm()
                .truncate()
                .layout_priority(1.0);
            ui.spacer();
            let blocked = busy || workspace.chat_model.is_none() || workspace.chat_input.trim().is_empty();
            // 发送中：按钮转圈并禁用，别让人重复发。
            let spec = ButtonSpec::new("发送")
                .icon(IconName::Send)
                .loading(busy)
                .disabled(blocked);
            if button(ui, "chat-send", spec) {
                submit = true;
            }
        });
    });
    if submit && !busy {
        let prompt = std::mem::take(&mut workspace.chat_input);
        if let Some(job) = workspace.send(prompt) {
            crate::runner::start(job);
        }
    }
}

/// 空对话时的欢迎区：一句说明与几个可点的建议。
fn empty_chat(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    ui.container(
        Style::column()
            .w_fill()
            .p(16)
            .gap(10)
            .bg(theme.background)
            .border(1, theme.border)
            .rounded(12)
            .shadow(8, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        ui_kit::icon_tile(ui, IconName::Sparkle, 40.0, true);
        ui.text("让 AI 帮你写下一章").font_bold();
        ui.text("查设定、列提纲、续写正文。它可以直接读写这部作品，写入前会先问你。")
            .muted()
            .text_sm();
        for (index, suggestion) in [
            "接着当前章节往下写",
            "列出这部作品的人物关系",
            "检查已埋伏笔有没有遗漏",
            "给下一章列三个方向",
        ]
        .into_iter()
        .enumerate()
        {
            if ui_kit::suggestion_chip(ui, ("chat-suggestion", index), suggestion) {
                workspace.chat_input = suggestion.to_owned();
            }
        }
    });
}
