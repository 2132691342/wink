//! 自动化工作流：左侧工作流列表，主区节点编排与运行。

use cpui::{IconName, Style, Ui};

use wink_core::Id;
use wink_core::workflow::{WorkflowNode, WorkflowNodeKind, WorkflowRunStatus};

use crate::button::{ButtonLook, ButtonSpec, button};
use crate::theme::card_shadow;
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section};
use super::history::format_time;

/// 左侧工作流列表。
pub(super) fn workflow_list(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    if button(
        ui,
        "workflow-create",
        ButtonSpec::new("新建工作流")
            .look(ButtonLook::Outline)
            .icon(IconName::Plus)
            .fill_width(),
    ) {
        workspace.create_workflow("整本书流水线");
    }
    if workspace.workflows.is_empty() {
        ui.column().w_fill().gap(6).px(4).py(12).children(|ui| {
            ui.text("还没有工作流").font_bold().text_sm();
            ui.text("新建一条工作流，把设定、人物、细节、规范与限制串起来，一次启动跑出多章。")
                .muted()
                .text_sm();
        });
        return;
    }
    let mut selected = workspace.workflow;
    let mut removed = None;
    for workflow in &workspace.workflows {
        ui.key(workflow.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.workflow;
                if ui
                    .sidebar_item(&mut pick, Some(workflow.id), &workflow.workflow_name)
                    .icon(IconName::GitBranch)
                    .clicked()
                {
                    selected = Some(workflow.id);
                }
                if button(
                    ui,
                    "workflow-delete",
                    ButtonSpec::new("删除工作流")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除工作流"),
                ) {
                    removed = Some(workflow.id);
                }
            });
        });
    }
    if let Some(id) = removed {
        workspace.pending_delete = Some(crate::DeleteAction::Workflow(id));
    }
    if selected != workspace.workflow {
        workspace.open_workflow(selected);
    }
}

/// 工作流主区：基本信息、节点编排、运行与记录。
pub(super) fn workflow_detail(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let Some(index) = workspace
        .workflow
        .and_then(|id| workspace.workflows.iter().position(|workflow| workflow.id == id))
    else {
        workflow_welcome(workspace, ui);
        return;
    };
    let workflow = workspace.workflows[index].clone();
    let theme = ui.theme();
    let running = workspace.workflow_running(workflow.id);
    let has_model = workspace.chat_model.is_some();
    let mut changed = false;
    let mut start_run = false;
    let mut cancel_run = false;
    let mut add_kind: Option<WorkflowNodeKind> = None;
    let mut move_node: Option<(Id, i64)> = None;
    let mut remove_node: Option<Id> = None;
    let progress = workspace.workflow_progress.clone();
    let note = workspace.workflow_note.clone();

    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::GitBranch,
            &workflow.workflow_name,
            &format!(
                "计划产出 {} 章 · {} 个节点",
                workflow.target_chapter_count,
                workspace.workflow_nodes.len()
            ),
            |ui| {
                if running {
                    if button(
                        ui,
                        "workflow-cancel",
                        ButtonSpec::new("停止").icon(IconName::Stop).look(ButtonLook::Danger),
                    ) {
                        cancel_run = true;
                    }
                } else {
                    let spec = ButtonSpec::new("运行")
                        .icon(IconName::Play)
                        .disabled(!has_model || !workflow.is_enabled);
                    let spec = if has_model {
                        spec
                    } else {
                        spec.tooltip("先绑定主对话模型")
                    };
                    if button(ui, "workflow-run", spec) {
                        start_run = true;
                    }
                }
            },
        );

        if let Some((done, total, step_text)) = &progress {
            let fraction = if *total == 0 { 0.0 } else { *done as f64 / *total as f64 };
            ui.container(
                Style::column()
                    .w_fill()
                    .p(14)
                    .gap(8)
                    .bg(theme.surface)
                    .border(1, theme.accent.alpha(0.4))
                    .rounded(14),
            )
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.spinner();
                    ui.text(step_text).font_bold().text_sm().truncate();
                    ui.spacer();
                    ui.text(format!("{done} / {total}"))
                        .muted()
                        .text_sm()
                        .tabular_nums(true);
                });
                ui.progress(fraction);
            });
        }
        if let Some((text, error)) = &note {
            ui.alert(text).tone(if *error {
                cpui::Tone::Danger
            } else {
                cpui::Tone::Success
            });
        }

        detail_section(
            ui,
            "基本设置",
            "工作流名称与本次计划产出的章节数",
            |ui| {
                ui.form().children(|ui| {
                    ui.field("名称").children(|ui| {
                        changed |= ui
                            .text_input(&mut workspace.workflows[index].workflow_name)
                            .w_fill()
                            .response()
                            .changed();
                    });
                    ui.field("说明").children(|ui| {
                        changed |= ui
                            .textarea(&mut workspace.workflows[index].workflow_description)
                            .max_rows(3)
                            .response()
                            .changed();
                    });
                    ui.row().w_fill().gap(14).items_center().children(|ui| {
                        ui.field("计划产出章数").children(|ui| {
                            changed |= ui
                                .number_input(&mut workspace.workflows[index].target_chapter_count, 1..=30)
                                .w(120)
                                .response()
                                .changed();
                        });
                        ui.field("启用").children(|ui| {
                            changed |= ui.switch(&mut workspace.workflows[index].is_enabled, "启用").changed();
                        });
                    });
                });
            },
        );
        if changed {
            let _ = workspace.db.update_workflow(&workspace.workflows[index]);
        }

        detail_section(
            ui,
            "节点编排",
            "按顺序执行：素材节点提供上下文，章纲、写作、审核节点产出内容",
            |ui| {
                ui.row().w_fill().gap(8).items_center().flex_wrap().children(|ui| {
                    ui.text("添加节点").muted().text_sm();
                    for kind in WorkflowNodeKind::ALL {
                        if button(
                            ui,
                            ("workflow-add-node", kind.key()),
                            ButtonSpec::new(kind.short_label())
                                .look(ButtonLook::Outline)
                                .icon(IconName::Plus)
                                .tooltip(kind.hint()),
                        ) {
                            add_kind = Some(kind);
                        }
                    }
                });
                let nodes = workspace.workflow_nodes.clone();
                if nodes.is_empty() {
                    ui.text("还没有节点。先加人物、设定、规范、限制，再加章纲、写作与审核。")
                        .muted()
                        .text_sm();
                }
                let count = nodes.len();
                for (node_index, node) in nodes.iter().enumerate() {
                    let mut edited = node.clone();
                    let mut node_changed = false;
                    node_card(
                        ui,
                        &mut edited,
                        node_index,
                        count,
                        &mut node_changed,
                        &mut move_node,
                        &mut remove_node,
                    );
                    if node_changed {
                        let _ = workspace.db.update_workflow_node(&edited);
                        workspace.workflow_nodes[node_index] = edited;
                    }
                }
                if let Some(kind) = add_kind
                    && let Ok(node) = workspace.db.create_workflow_node(workflow.id, kind)
                {
                    workspace.workflow_nodes.push(node);
                }
                if let Some((node_id, direction)) = move_node {
                    workspace.move_workflow_node(node_id, direction);
                }
                if let Some(node_id) = remove_node {
                    let _ = workspace.db.delete_workflow_node(node_id);
                    workspace.workflow_nodes.retain(|node| node.id != node_id);
                }
            },
        );

        detail_section(ui, "运行记录", "最近 8 次运行的状态与摘要", |ui| {
            if workspace.workflow_runs.is_empty() {
                ui.text("还没有运行记录。配好节点后点右上角「运行」。")
                    .muted()
                    .text_sm();
                return;
            }
            for run in &workspace.workflow_runs {
                let tone = match run.run_status {
                    WorkflowRunStatus::Running => cpui::Tone::Accent,
                    WorkflowRunStatus::Completed => cpui::Tone::Success,
                    WorkflowRunStatus::Failed => cpui::Tone::Danger,
                    WorkflowRunStatus::Cancelled => cpui::Tone::Warning,
                };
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
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.badge(run.run_status.label()).tone(tone);
                        ui.text(format_time(run.started_at)).muted().text_sm();
                        ui.spacer();
                    });
                    if !run.run_summary.trim().is_empty() {
                        ui.text(&run.run_summary).text_sm().selectable();
                    }
                });
            }
        });
    });

    if start_run && let Some(job) = workspace.run_workflow(workflow.id) {
        workspace.workflow_note = None;
        workspace.workflow_progress = Some((0, 0, "准备运行…".to_owned()));
        crate::runner::start(job);
    }
    if cancel_run {
        crate::runner::cancel_job(crate::runner::JobTag::Workflow(workflow.id));
    }
    let _ = theme;
}

/// 一个节点卡片：种类徽标、标题、内容与排序/删除按钮。
fn node_card(
    ui: &mut Ui<'_>,
    node: &mut WorkflowNode,
    index: usize,
    count: usize,
    changed: &mut bool,
    move_node: &mut Option<(Id, i64)>,
    remove_node: &mut Option<Id>,
) {
    let theme = ui.theme();
    let kind = node.node_kind;
    ui.key(node.id, |ui| {
        ui.container(
            Style::column()
                .w_fill()
                .p(12)
                .gap(8)
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(12)
                .shadow(6, 1, card_shadow(&theme)),
        )
        .children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.badge(format!("{} · {}", index + 1, kind.short_label()))
                    .tone(node_tone(kind));
                *changed |= ui
                    .text_input(&mut node.node_title)
                    .w_fill()
                    .placeholder("节点标题")
                    .response()
                    .changed();
                *changed |= ui.switch(&mut node.is_enabled, "启用").changed();
                if button(
                    ui,
                    "workflow-node-up",
                    ButtonSpec::new("上移")
                        .icon(IconName::ChevronUp)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .disabled(index == 0),
                ) {
                    *move_node = Some((node.id, -1));
                }
                if button(
                    ui,
                    "workflow-node-down",
                    ButtonSpec::new("下移")
                        .icon(IconName::ChevronDown)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .disabled(index + 1 >= count),
                ) {
                    *move_node = Some((node.id, 1));
                }
                if button(
                    ui,
                    "workflow-node-delete",
                    ButtonSpec::new("删除节点")
                        .icon(IconName::Trash)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip("删除节点"),
                ) {
                    *remove_node = Some(node.id);
                }
            });
            ui.text(kind.hint()).muted().text_sm();
            let placeholder = match kind {
                WorkflowNodeKind::Constraint => "写明必须遵守的限制，如：第三人称有限视角、每章 2000 字、禁用破折号",
                WorkflowNodeKind::Outline => "补充章纲规划的要求，如：前三章必须出现核心冲突",
                WorkflowNodeKind::Write => "补充写作要求，如：多用短句、对话推动情节",
                WorkflowNodeKind::Review => "补充审核重点，如：检查人物动机与信息边界",
                _ => "补充素材说明（可留空，会自动读取作品库里的资料）",
            };
            *changed |= ui
                .textarea(&mut node.node_content)
                .max_rows(4)
                .placeholder(placeholder)
                .response()
                .changed();
            match kind {
                WorkflowNodeKind::Write => {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.text("每章目标字数").muted().text_sm();
                        *changed |= ui
                            .number_input(&mut node.node_word_count, 100..=20_000)
                            .w(140)
                            .response()
                            .changed();
                    });
                }
                WorkflowNodeKind::Review => {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.text("发现问题时自动修订").muted().text_sm();
                        *changed |= ui.switch(&mut node.is_auto_fix, "自动修订").changed();
                    });
                }
                _ => {}
            }
        });
    });
}

/// 节点种类对应的徽标配色。
fn node_tone(kind: WorkflowNodeKind) -> cpui::Tone {
    match kind {
        WorkflowNodeKind::Character | WorkflowNodeKind::Setting | WorkflowNodeKind::Detail => cpui::Tone::Accent,
        WorkflowNodeKind::Rule | WorkflowNodeKind::Constraint => cpui::Tone::Warning,
        WorkflowNodeKind::Outline => cpui::Tone::Success,
        WorkflowNodeKind::Write => cpui::Tone::Success,
        WorkflowNodeKind::Review => cpui::Tone::Neutral,
    }
}

/// 没有选中工作流时的欢迎页。
fn workflow_welcome(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let mut create = false;
    ui.column().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::GitBranch,
            "自动化工作流",
            "把设定、人物、细节、规范与限制串成流水线，一次启动跑出多章甚至整本书",
            |_| {},
        );
        ui.container(
            Style::column()
                .w_fill()
                .p(20)
                .gap(12)
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14),
        )
        .children(|ui| {
            ui_kit::section_heading(ui, "怎么做", "");
            for line in [
                "1. 新建一条工作流，按需要添加人物、设定、细节、写作规范与限制条件节点。",
                "2. 添加章纲规划、正文写作、内容审核节点，设定计划产出的章节数。",
                "3. 点「运行」，后台会连续产出章节；每章都会留版本快照，可以随时回滚。",
            ] {
                ui.text(line).text_sm();
            }
            if button(
                ui,
                "workflow-create-first",
                ButtonSpec::new("新建工作流")
                    .icon(IconName::Plus)
                    .look(ButtonLook::Primary)
                    .size(crate::button::ButtonSize::Medium),
            ) {
                create = true;
            }
        });
    });
    if create {
        workspace.create_workflow("整本书流水线");
    }
}
