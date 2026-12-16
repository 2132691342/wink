//! 自动化工作流：左侧工作流列表，主区流水线总览、节点编排、运行进度与运行记录。

use cpui::{Color, IconName, Motion, Style, Theme, Ui};

use wink_core::Id;
use wink_core::workflow::{Workflow, WorkflowNode, WorkflowNodeKind, WorkflowRun, WorkflowRunStatus};

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::theme::{accent_tint, card_shadow};
use crate::ui_kit;

use super::Workspace;
use super::detail_kit::{detail_header, detail_section};
use super::history::format_time;

/// 过渡曲线：悬停、阶段高亮与状态切换共用。
fn transition() -> Motion {
    Motion::new(0.22).cubic_bezier(0.2, 0.0, 0.2, 1.0)
}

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
        let running = workspace.workflow_running(workflow.id)
            || (workspace.workflow == Some(workflow.id) && workspace.workflow_progress.is_some());
        ui.key(workflow.id, |ui| {
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                let mut pick = workspace.workflow;
                let mut item = ui
                    .sidebar_item(&mut pick, Some(workflow.id), &workflow.workflow_name)
                    .icon(IconName::GitBranch);
                if running {
                    item = item.badge("运行中");
                }
                if item.clicked() {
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
    let progress = workspace.workflow_progress.clone();
    let running =
        workspace.workflow_running(workflow.id) || (workspace.workflow == Some(workflow.id) && progress.is_some());
    let has_model = workspace.chat_model.is_some();
    let active_kind = progress.as_ref().and_then(|(_, _, step_text)| active_stage(step_text));
    let mut changed = false;
    let mut start_run = false;
    let mut cancel_run = false;
    let mut add_kind: Option<WorkflowNodeKind> = None;
    let mut move_node: Option<(Id, i64)> = None;
    let mut remove_node: Option<Id> = None;
    let note = workspace.workflow_note.clone();

    ui.scroll().fill().p(20).gap(14).children(|ui| {
        detail_header(
            ui,
            IconName::GitBranch,
            &workflow.workflow_name,
            &header_subtitle(&workflow, workspace.workflow_nodes.len(), running),
            |ui| {
                if running {
                    if button(
                        ui,
                        "workflow-cancel",
                        ButtonSpec::new("停止")
                            .icon(IconName::Stop)
                            .look(ButtonLook::Danger)
                            .tooltip("停止本次运行，已经写出的章节会保留"),
                    ) {
                        cancel_run = true;
                    }
                } else {
                    let mut spec = ButtonSpec::new("运行")
                        .icon(IconName::Play)
                        .disabled(!has_model || !workflow.is_enabled);
                    if !has_model {
                        spec = spec.tooltip("先绑定主对话模型");
                    } else if !workflow.is_enabled {
                        spec = spec.tooltip("工作流已停用，先在基本设置里启用");
                    } else {
                        spec = spec.tooltip("按节点顺序连续产出章节");
                    }
                    if button(ui, "workflow-run", spec) {
                        start_run = true;
                    }
                }
            },
        );

        if let Some((done, total, step_text)) = &progress {
            run_progress_card(ui, *done, *total, step_text, active_kind, running);
        }
        if let Some((text, error)) = &note {
            ui.alert(text).tone(if *error {
                cpui::Tone::Danger
            } else {
                cpui::Tone::Success
            });
        }

        pipeline_overview(ui, &workflow, &workspace.workflow_nodes, active_kind);

        detail_section(
            ui,
            "基本设置",
            "工作流名称、计划产出章数与启用状态",
            |ui| {
                ui.form().children(|ui| {
                    ui.field("工作流名称").children(|ui| {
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
                    ui.row().w_fill().gap(18).items_start().flex_wrap().children(|ui| {
                        ui.field("计划产出章数").children(|ui| {
                            ui.column().gap(6).children(|ui| {
                                ui.row().gap(8).items_center().children(|ui| {
                                    changed |= ui
                                        .number_input(&mut workspace.workflows[index].target_chapter_count, 1..=30)
                                        .w(120)
                                        .response()
                                        .changed();
                                    for preset in [3_i64, 5, 10, 20] {
                                        let selected = workspace.workflows[index].target_chapter_count == preset;
                                        let label = format!("{preset} 章");
                                        let spec = ButtonSpec::new(&label).look(if selected {
                                            ButtonLook::Primary
                                        } else {
                                            ButtonLook::Outline
                                        });
                                        if button(ui, ("workflow-target", preset), spec) {
                                            workspace.workflows[index].target_chapter_count = preset;
                                            changed = true;
                                        }
                                    }
                                });
                                ui.text("一次最多连续产出 30 章；整本书可以分多次运行。")
                                    .muted()
                                    .text_sm();
                            });
                        });
                        ui.field("状态").children(|ui| {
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
                node_palette(ui, &mut add_kind);
                let nodes = workspace.workflow_nodes.clone();
                if nodes.is_empty() {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .p(12)
                            .gap(8)
                            .items_center()
                            .bg(theme.background)
                            .border(1, theme.border)
                            .rounded(10),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Info).size(15).text_color(theme.muted_foreground);
                        ui.text("还没有节点。先加人物、设定、规范、限制，再加章纲、写作与审核。")
                            .muted()
                            .text_sm();
                    });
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
                        active_kind,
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

        detail_section(
            ui,
            "运行记录",
            "最近 8 次运行的状态、用时与摘要",
            |ui| {
                if workspace.workflow_runs.is_empty() {
                    ui.container(
                        Style::row()
                            .w_fill()
                            .p(12)
                            .gap(8)
                            .items_center()
                            .bg(theme.background)
                            .border(1, theme.border)
                            .rounded(10),
                    )
                    .children(|ui| {
                        ui.icon(IconName::Clock).size(15).text_color(theme.muted_foreground);
                        ui.text("还没有运行记录。配好节点后点右上角「运行」。")
                            .muted()
                            .text_sm();
                    });
                    return;
                }
                for run in &workspace.workflow_runs {
                    run_card(ui, run);
                }
            },
        );
    });

    if start_run && let Some(job) = workspace.run_workflow(workflow.id) {
        workspace.workflow_note = None;
        workspace.workflow_progress = Some((0, 0, "准备运行…".to_owned()));
        crate::runner::start(job);
    }
    if cancel_run {
        crate::runner::cancel_job(crate::runner::JobTag::Workflow(workflow.id));
    }
}

/// 页头副标题：运行中优先说明状态。
fn header_subtitle(workflow: &Workflow, node_count: usize, running: bool) -> String {
    if running {
        format!(
            "正在运行 · 计划产出 {} 章 · {} 个节点",
            workflow.target_chapter_count, node_count
        )
    } else {
        format!(
            "计划产出 {} 章 · {} 个节点 · {}",
            workflow.target_chapter_count,
            node_count,
            if workflow.is_enabled { "已启用" } else { "已停用" }
        )
    }
}

/// 当前运行阶段：从进度说明里判断正在执行哪一类生成节点。
fn active_stage(step_text: &str) -> Option<WorkflowNodeKind> {
    if step_text.contains("章纲") {
        Some(WorkflowNodeKind::Outline)
    } else if step_text.contains("已写出") || step_text.contains("写作") {
        Some(WorkflowNodeKind::Write)
    } else if step_text.contains("审核") {
        Some(WorkflowNodeKind::Review)
    } else {
        None
    }
}

/// 运行中的进度卡片：转圈图标、阶段徽标、当前步骤与进度条。
fn run_progress_card(
    ui: &mut Ui<'_>,
    done: usize,
    total: usize,
    step_text: &str,
    active_kind: Option<WorkflowNodeKind>,
    running: bool,
) {
    let theme = ui.theme();
    let pulse = ui.animate_with("workflow-progress-pulse", if running { 1.0 } else { 0.0 }, transition());
    let fraction = if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).clamp(0.0, 1.0)
    };
    let percent = (fraction * 100.0).round() as i32;
    let border = theme.accent.alpha(0.35 + 0.35 * pulse);
    let tint = accent_tint(&theme);
    ui.container(
        Style::column()
            .w_fill()
            .p(14)
            .gap(10)
            .bg(tint.mix(theme.surface, 0.55))
            .border(1, border)
            .rounded(14)
            .shadow(10, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.container(
                Style::default()
                    .size(40, 40)
                    .center()
                    .rounded(12)
                    .bg(theme.surface)
                    .border(1, theme.accent.alpha(0.35)),
            )
            .children(|ui| {
                ui.spinner();
            });
            ui.column().gap(4).layout_priority(1.0).children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.text("正在运行工作流").font_bold().text_sm();
                    if let Some(kind) = active_kind {
                        ui.badge(format!("当前：{}", kind.label())).tone(node_tone(kind));
                    }
                });
                ui.text(step_text).muted().text_sm().truncate();
            });
            ui.column().gap(2).items_end().children(|ui| {
                ui.text(if total == 0 {
                    "准备中".to_owned()
                } else {
                    format!("{done} / {total}")
                })
                .font_bold()
                .text_sm()
                .tabular_nums(true);
                ui.text(format!("{percent}%")).muted().text_sm().tabular_nums(true);
            });
        });
        ui.progress(fraction);
        ui.text("完成后会刷新章节树与字数；可以随时停止，已经写出的章节会保留。")
            .muted()
            .text_sm();
    });
}

/// 流水线总览：素材 → 章纲 → 写作 → 审核四个阶段的状态与当前高亮。
fn pipeline_overview(
    ui: &mut Ui<'_>,
    workflow: &Workflow,
    nodes: &[WorkflowNode],
    active_kind: Option<WorkflowNodeKind>,
) {
    let theme = ui.theme();
    let enabled: Vec<&WorkflowNode> = nodes.iter().filter(|node| node.is_enabled).collect();
    let enabled_material = enabled.iter().filter(|node| node.node_kind.is_material()).count();
    let total_material = nodes.iter().filter(|node| node.node_kind.is_material()).count();
    let has_outline = enabled.iter().any(|node| node.node_kind == WorkflowNodeKind::Outline);
    let write_node = enabled.iter().find(|node| node.node_kind == WorkflowNodeKind::Write);
    let review_nodes: Vec<&&WorkflowNode> = enabled
        .iter()
        .filter(|node| node.node_kind == WorkflowNodeKind::Review)
        .collect();
    let word_count = write_node.map(|node| node.node_word_count).unwrap_or(2000);
    let auto_fix = review_nodes.iter().any(|node| node.is_auto_fix);
    let stages = [
        StageInfo {
            title: "素材准备",
            hint: if total_material == 0 {
                "不附加素材".to_owned()
            } else {
                format!("{enabled_material} / {total_material} 个素材节点")
            },
            icon: IconName::Layers,
            enabled: enabled_material > 0 || total_material == 0,
            active: false,
        },
        StageInfo {
            title: "章纲规划",
            hint: if has_outline {
                "生成章纲".to_owned()
            } else {
                "未启用".to_owned()
            },
            icon: IconName::ListTree,
            enabled: has_outline,
            active: active_kind == Some(WorkflowNodeKind::Outline),
        },
        StageInfo {
            title: "正文写作",
            hint: match write_node {
                Some(_) => format!(
                    "{} 章 · {} 字/章",
                    workflow.target_chapter_count,
                    crate::text::format_words(word_count.max(0) as usize)
                ),
                None => "未启用".to_owned(),
            },
            icon: IconName::PenTool,
            enabled: write_node.is_some(),
            active: active_kind == Some(WorkflowNodeKind::Write),
        },
        StageInfo {
            title: "内容审核",
            hint: match (review_nodes.is_empty(), auto_fix) {
                (true, _) => "未启用".to_owned(),
                (false, true) => format!("{} 个 · 自动修订", review_nodes.len()),
                (false, false) => format!("{} 个 · 只检查", review_nodes.len()),
            },
            icon: IconName::Eye,
            enabled: !review_nodes.is_empty(),
            active: active_kind == Some(WorkflowNodeKind::Review),
        },
    ];
    ui.container(
        Style::column()
            .w_fill()
            .p(14)
            .gap(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(14)
            .shadow(8, 2, card_shadow(&theme)),
    )
    .children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui_kit::section_heading(ui, "流水线总览", "素材 → 章纲 → 写作 → 审核");
            ui.spacer();
            ui.text(format!("{}/{} 个节点已启用", enabled.len(), nodes.len()))
                .muted()
                .text_sm()
                .tabular_nums(true);
        });
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            for (index, stage) in stages.iter().enumerate() {
                stage_card(ui, index, stage);
                if index + 1 < stages.len() {
                    ui.icon(IconName::ArrowRight)
                        .size(14)
                        .text_color(theme.muted_foreground);
                }
            }
        });
    });
}

/// 流水线上的一个阶段。
struct StageInfo {
    /// 阶段名。
    title: &'static str,
    /// 一句话状态说明。
    hint: String,
    /// 图标。
    icon: IconName,
    /// 是否有启用的节点。
    enabled: bool,
    /// 是否正在执行。
    active: bool,
}

/// 单个阶段卡片：启用有底色与勾，正在执行时高亮并转圈。
fn stage_card(ui: &mut Ui<'_>, index: usize, stage: &StageInfo) {
    let theme = ui.theme();
    let pulse = ui.animate_with(
        ("workflow-stage", index),
        if stage.active { 1.0 } else { 0.0 },
        transition(),
    );
    let tint = accent_tint(&theme);
    let background = theme.background.mix(tint, pulse);
    let border = theme.border.mix(theme.accent, pulse);
    let opacity = if stage.enabled || stage.active { 1.0 } else { 0.55 };
    let icon_color = if stage.active {
        theme.accent
    } else if stage.enabled {
        theme.foreground
    } else {
        theme.muted_foreground
    };
    ui.container(
        Style::column()
            .w_fill()
            .p(10)
            .gap(6)
            .bg(background)
            .border(1, border)
            .rounded(10)
            .opacity(opacity),
    )
    .layout_priority(1.0)
    .children(|ui| {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            ui.container(Style::default().size(26, 26).center().rounded(8).bg(if stage.active {
                tint
            } else {
                theme.surface
            }))
            .children(|ui| {
                if stage.active {
                    ui.spinner();
                } else {
                    ui.icon(stage.icon).size(14).text_color(icon_color);
                }
            });
            ui.text(stage.title)
                .font_bold()
                .text_sm()
                .truncate()
                .layout_priority(1.0);
            ui.spacer();
            if stage.enabled && !stage.active {
                ui.icon(IconName::Check).size(12).text_color(theme.success);
            }
        });
        ui.text(&stage.hint).muted().text_sm().truncate();
    });
}

/// 添加节点区：按「素材节点」与「生成节点」两组排列。
fn node_palette(ui: &mut Ui<'_>, add_kind: &mut Option<WorkflowNodeKind>) {
    ui.column().w_fill().gap(8).children(|ui| {
        palette_row(ui, "素材节点", "不调用模型", &WorkflowNodeKind::ALL[..5], add_kind);
        palette_row(ui, "生成节点", "调用模型产出", &WorkflowNodeKind::ALL[5..], add_kind);
    });
}

/// 一组添加按钮：左侧组名与说明，右侧一排可点的节点种类。
fn palette_row(
    ui: &mut Ui<'_>,
    group_title: &str,
    group_hint: &str,
    kinds: &[WorkflowNodeKind],
    add_kind: &mut Option<WorkflowNodeKind>,
) {
    ui.row().w_fill().gap(10).items_center().flex_wrap().children(|ui| {
        ui.column().gap(1).w(108).children(|ui| {
            ui.text(group_title).text_sm().font_bold();
            ui.text(group_hint).muted().text_sm().truncate();
        });
        for kind in kinds {
            if button(
                ui,
                ("workflow-add-node", kind.key()),
                ButtonSpec::new(kind.short_label())
                    .look(ButtonLook::Outline)
                    .icon(IconName::Plus)
                    .tooltip(kind.hint()),
            ) {
                *add_kind = Some(*kind);
            }
        }
    });
}

/// 一个节点卡片：编号、种类徽标、标题、启用开关、排序与折叠；展开后可编辑内容。
#[allow(clippy::too_many_arguments)]
fn node_card(
    ui: &mut Ui<'_>,
    node: &mut WorkflowNode,
    index: usize,
    count: usize,
    active_kind: Option<WorkflowNodeKind>,
    changed: &mut bool,
    move_node: &mut Option<(Id, i64)>,
    remove_node: &mut Option<Id>,
) {
    let theme = ui.theme();
    let kind = node.node_kind;
    let color = node_color(kind, &theme);
    let active = active_kind == Some(kind) && !kind.is_material();
    let pulse = ui.animate_with(
        ("workflow-node-active", node.id),
        if active { 1.0 } else { 0.0 },
        transition(),
    );
    let border = theme.border.mix(theme.accent, pulse);
    let shadow = card_shadow(&theme).alpha(0.06 + 0.08 * pulse);
    let collapsed_key = ("workflow-node-collapsed", node.id);
    let mut collapsed = ui.local(collapsed_key, || false);
    ui.key(node.id, |ui| {
        ui.container(
            Style::column()
                .w_fill()
                .p(12)
                .gap(8)
                .bg(theme.surface)
                .border(1, border)
                .rounded(12)
                .shadow(10, 2.0 + 2.0 * pulse, shadow),
        )
        .children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.container(Style::default().size(28, 28).center().rounded(14).bg(color.alpha(0.14)))
                    .children(|ui| {
                        if active {
                            ui.spinner();
                        } else {
                            ui.text(format!("{}", index + 1))
                                .font_bold()
                                .text_sm()
                                .text_color(color)
                                .tabular_nums(true);
                        }
                    });
                ui.badge(kind.short_label()).tone(node_tone(kind));
                *changed |= ui
                    .text_input(&mut node.node_title)
                    .w_fill()
                    .placeholder("节点标题")
                    .response()
                    .changed();
                let enabled_tip = if node.is_enabled {
                    "停用这个节点"
                } else {
                    "启用这个节点"
                };
                *changed |= ui.switch(&mut node.is_enabled, "启用").tooltip(enabled_tip).changed();
                let toggle_label = if collapsed { "展开节点" } else { "收起节点" };
                if button(
                    ui,
                    "workflow-node-toggle",
                    ButtonSpec::new(toggle_label)
                        .icon(if collapsed {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronUp
                        })
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .tooltip(toggle_label),
                ) {
                    collapsed = !collapsed;
                }
                if button(
                    ui,
                    "workflow-node-up",
                    ButtonSpec::new("上移")
                        .icon(IconName::ArrowUp)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .disabled(index == 0)
                        .tooltip(if index == 0 {
                            "已经是第一个节点"
                        } else {
                            "上移"
                        }),
                ) {
                    *move_node = Some((node.id, -1));
                }
                if button(
                    ui,
                    "workflow-node-down",
                    ButtonSpec::new("下移")
                        .icon(IconName::ArrowDown)
                        .look(ButtonLook::Ghost)
                        .icon_only()
                        .disabled(index + 1 >= count)
                        .tooltip(if index + 1 >= count {
                            "已经是最后一个节点"
                        } else {
                            "下移"
                        }),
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
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.icon(IconName::Info).size(12).text_color(theme.muted_foreground);
                ui.text(kind.hint()).muted().text_sm().truncate().layout_priority(1.0);
            });
            if collapsed {
                let preview = if node.node_content.trim().is_empty() {
                    "点击展开编辑节点内容".to_owned()
                } else {
                    crate::text::excerpt(node.node_content.trim(), 90)
                };
                ui.text(preview).muted().text_sm().line_clamp(2);
                return;
            }
            ui.container(
                Style::column()
                    .w_fill()
                    .gap(8)
                    .opacity(if node.is_enabled { 1.0 } else { 0.6 }),
            )
            .children(|ui| {
                let placeholder = match kind {
                    WorkflowNodeKind::Constraint => {
                        "写明必须遵守的限制，如：第三人称有限视角、每章 2000 字、禁用破折号"
                    }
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
                            ui.text("字").muted().text_sm();
                        });
                    }
                    WorkflowNodeKind::Review => {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.text("发现问题时自动修正正文").muted().text_sm();
                            *changed |= ui.switch(&mut node.is_auto_fix, "自动修订").changed();
                        });
                    }
                    _ => {}
                }
            });
        });
    });
    ui.local_mut(collapsed_key, || false, |saved| *saved = collapsed);
}

/// 节点种类对应的徽标配色。
fn node_tone(kind: WorkflowNodeKind) -> cpui::Tone {
    match kind {
        WorkflowNodeKind::Character | WorkflowNodeKind::Setting | WorkflowNodeKind::Detail => cpui::Tone::Accent,
        WorkflowNodeKind::Rule | WorkflowNodeKind::Constraint => cpui::Tone::Warning,
        WorkflowNodeKind::Outline => cpui::Tone::Accent,
        WorkflowNodeKind::Write => cpui::Tone::Success,
        WorkflowNodeKind::Review => cpui::Tone::Neutral,
    }
}

/// 节点编号圆点的配色。
fn node_color(kind: WorkflowNodeKind, theme: &Theme) -> Color {
    match node_tone(kind) {
        cpui::Tone::Accent => theme.accent,
        cpui::Tone::Warning => theme.warning,
        cpui::Tone::Success => theme.success,
        cpui::Tone::Danger => theme.danger,
        _ => theme.muted_foreground,
    }
}

/// 一条运行记录：状态、时间、用时与摘要。
fn run_card(ui: &mut Ui<'_>, run: &WorkflowRun) {
    let theme = ui.theme();
    let (tone, color) = match run.run_status {
        WorkflowRunStatus::Running => (cpui::Tone::Accent, theme.accent),
        WorkflowRunStatus::Completed => (cpui::Tone::Success, theme.success),
        WorkflowRunStatus::Failed => (cpui::Tone::Danger, theme.danger),
        WorkflowRunStatus::Cancelled => (cpui::Tone::Warning, theme.warning),
    };
    ui.container(
        Style::column()
            .w_fill()
            .p(12)
            .gap(8)
            .bg(theme.background)
            .border(1, theme.border)
            .rounded(12),
    )
    .children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.container(Style::default().size(26, 26).center().rounded(13).bg(color.alpha(0.14)))
                .children(|ui| match run.run_status {
                    WorkflowRunStatus::Running => {
                        ui.spinner();
                    }
                    WorkflowRunStatus::Completed => {
                        ui.icon(IconName::Check).size(13).text_color(color);
                    }
                    WorkflowRunStatus::Failed => {
                        ui.icon(IconName::Close).size(13).text_color(color);
                    }
                    WorkflowRunStatus::Cancelled => {
                        ui.icon(IconName::Stop).size(13).text_color(color);
                    }
                });
            ui.badge(run.run_status.label()).tone(tone);
            ui.text(format_time(run.started_at)).muted().text_sm();
            if let Some(finished_at) = run.finished_at
                && finished_at >= run.started_at
            {
                ui.text(format!("· 用时 {}", format_duration(finished_at - run.started_at)))
                    .muted()
                    .text_sm();
            }
            ui.spacer();
        });
        let lines: Vec<&str> = run
            .run_summary
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            ui.text("暂无摘要").muted().text_sm();
            return;
        }
        let shown = lines.len().min(6);
        for line in &lines[..shown] {
            ui.row().w_fill().gap(6).items_start().children(|ui| {
                ui.text("·").muted().text_sm();
                ui.text(*line).text_sm().selectable().layout_priority(1.0);
            });
        }
        if lines.len() > shown {
            ui.text(format!("还有 {} 行摘要", lines.len() - shown))
                .muted()
                .text_sm();
        }
    });
}

/// 用时：不到一秒、若干秒或几分几秒。
fn format_duration(millis: i64) -> String {
    if millis < 1000 {
        return "不到 1 秒".to_owned();
    }
    let seconds = (millis + 500) / 1000;
    if seconds < 60 {
        format!("{seconds} 秒")
    } else {
        format!("{} 分 {} 秒", seconds / 60, seconds % 60)
    }
}

/// 没有选中工作流时的欢迎页：三步说明与新建按钮。
fn workflow_welcome(workspace: &mut Workspace, ui: &mut Ui<'_>) {
    let theme = ui.theme();
    let mut create = false;
    ui.scroll().fill().p(20).gap(14).children(|ui| {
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
                .p(18)
                .gap(14)
                .bg(theme.surface)
                .border(1, theme.border)
                .rounded(14)
                .shadow(8, 2, card_shadow(&theme)),
        )
        .children(|ui| {
            ui_kit::section_heading(ui, "三步跑起来", "不用先懂节点图，新建后自带默认流程");
            for (number, icon, title, description) in [
                (
                    1,
                    IconName::Layers,
                    "准备素材",
                    "把人物档案、设定元素、细节文档、写作规范与限制条件加进流水线；素材节点只收集上下文，不调用模型。",
                ),
                (
                    2,
                    IconName::ListTree,
                    "规划与写作",
                    "添加章纲规划、正文写作、内容审核节点，设定计划产出的章节数与每章目标字数。",
                ),
                (
                    3,
                    IconName::Play,
                    "一次启动",
                    "点「运行」，后台连续产出章节；每章都会留版本快照，可以随时回滚，也可以随时停止。",
                ),
            ] {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.container(Style::default().size(30, 30).center().rounded(15).bg(theme.accent))
                        .children(|ui| {
                            ui.text(format!("{number}"))
                                .font_bold()
                                .text_sm()
                                .text_color(theme.accent_foreground)
                                .tabular_nums(true);
                        });
                    ui_kit::icon_tile(ui, icon, 36.0, true);
                    ui.column().gap(2).layout_priority(1.0).children(|ui| {
                        ui.text(title).font_bold();
                        ui.text(description).muted().text_sm();
                    });
                });
            }
            ui.separator();
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text("新建后会带好人物、设定、章纲、写作、审核五个默认节点。")
                    .muted()
                    .text_sm()
                    .layout_priority(1.0);
                if button(
                    ui,
                    "workflow-create-first",
                    ButtonSpec::new("新建工作流")
                        .icon(IconName::Plus)
                        .look(ButtonLook::Primary)
                        .size(ButtonSize::Medium),
                ) {
                    create = true;
                }
            });
        });
    });
    if create {
        workspace.create_workflow("整本书流水线");
    }
}
