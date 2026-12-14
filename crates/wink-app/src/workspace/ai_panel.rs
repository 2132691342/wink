//! AI 面板：对话消息、工具步骤与输入框。

use cpui::{IconName, Ui};

use wink_core::ai::MessageKind;

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::runner::{Job, JobTag};

use super::Workspace;

/// AI 面板：对话。
pub(super) fn ai_panel(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let has_model = workspace.model.is_some();
    let busy = workspace.busy();
    ui.column().fill().bg(theme.muted).children(|ui| {
        ui.row()
            .w_fill()
            .px(10)
            .py(6)
            .gap(6)
            .items_center()
            .bordered()
            .children(|ui| {
                ui.icon(IconName::Sparkle);
                ui.text("对话").font_bold();
                ui.spacer();
                if workspace.session.is_some() {
                    let extracting = workspace
                        .session
                        .is_some_and(|id| crate::runner::is_running(crate::runner::JobTag::Session(id)));
                    let spec = ButtonSpec::new("提取记忆")
                        .icon(IconName::Lightbulb)
                        .look(ButtonLook::Ghost)
                        .loading(extracting)
                        .disabled(busy || !has_model);
                    if button(ui, "memory-extract", spec)
                        && let (Some(session), Some(model)) = (workspace.session, workspace.model)
                    {
                        crate::runner::start(Job::ExtractMemory {
                            work: workspace.work.id,
                            session,
                            model,
                        });
                    }
                    if button(
                        ui,
                        "session-new",
                        ButtonSpec::new("新会话").icon(IconName::Plus).look(ButtonLook::Ghost),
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
            ui.alert("还没有可用的模型。到「设置 → 供应商与模型」里添加供应商并绑定主对话。")
                .tone(cpui::Tone::Warning);
        }
        chat_panel(workspace, ui, busy);
    });
}

fn chat_panel(workspace: &mut Workspace, ui: &mut Ui<'_>, busy: bool) {
    let theme = ui.theme();
    ui.scroll().fill().px(10).py(8).gap(10).stick_to_end().children(|ui| {
        for message in &workspace.messages {
            let mine = message.message_role == "user";
            let background = if mine { theme.accent.alpha(0.16) } else { theme.surface };
            ui.column()
                .w_fill()
                .p(10)
                .gap(4)
                .bg(background)
                .rounded_lg()
                .children(|ui| {
                    let who = match (&message.speaker_name, mine) {
                        (Some(speaker), _) => speaker.clone(),
                        (None, true) => "你".to_owned(),
                        (None, false) => "AI".to_owned(),
                    };
                    ui.text(who).muted().text_sm().font_bold();
                    if let Some(reasoning) = message.reasoning_content.as_deref().filter(|text| !text.is_empty()) {
                        ui.text(reasoning).muted().text_sm().italic();
                    }
                    if !message.message_content.trim().is_empty() {
                        ui.text(&message.message_content).selectable();
                    }
                    if message.message_kind == MessageKind::ToolCall {
                        ui.text("（调用了工具）").muted().text_sm();
                    }
                });
        }
        if !workspace.steps.is_empty() || !workspace.streaming.is_empty() || !workspace.reasoning.is_empty() {
            ui.column()
                .w_fill()
                .p(10)
                .gap(4)
                .bg(theme.surface)
                .rounded_lg()
                .children(|ui| {
                    for (tool, summary, ok) in &workspace.steps {
                        let mark = match ok {
                            None => "…",
                            Some(true) => "✓",
                            Some(false) => "✗",
                        };
                        ui.text(format!("{mark} {tool} {summary}")).muted().text_sm().mono();
                    }
                    if !workspace.reasoning.is_empty() {
                        ui.text(&workspace.reasoning).muted().text_sm().italic();
                    }
                    if !workspace.streaming.is_empty() {
                        ui.text(&workspace.streaming).selectable();
                    } else {
                        ui.spinner();
                    }
                });
        }
        if workspace.messages.is_empty() && workspace.streaming.is_empty() {
            ui.text("让 AI 帮你写下一章、查设定、列提纲。它可以直接读写这部作品。")
                .muted()
                .text_sm();
        }
    });
    let mut submit = false;
    ui.row()
        .w_fill()
        .px(10)
        .py(8)
        .gap(6)
        .items_end()
        .bordered()
        .children(|ui| {
            let input = ui
                .textarea(&mut workspace.input)
                .w_fill()
                .max_rows(6)
                .placeholder("说点什么…（Enter 发送）");
            submit = input.submitted();
            let blocked = busy || workspace.model.is_none() || workspace.input.trim().is_empty();
            // 发送中：按钮转圈并禁用，别让人重复发。
            let spec = ButtonSpec::new("发送")
                .icon(IconName::Send)
                .loading(busy)
                .disabled(blocked);
            if button(ui, "chat-send", spec) {
                submit = true;
            }
        });
    if submit && !busy {
        let prompt = std::mem::take(&mut workspace.input);
        if let Some(job) = workspace.send(prompt) {
            crate::runner::start(job);
        }
    }
}
