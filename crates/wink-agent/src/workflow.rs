//! 自动化工作流：素材节点（人物、设定、细节、规范、限制）组成素材包，按章纲 → 正文 → 审核
//! 的顺序连续产出若干章；不经过工具循环，直接调用模型并把结果写进作品库。

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Deserialize;
use wink_core::Id;
use wink_core::ai::{Feature, UsageRecord};
use wink_core::chat::{ChatMessage, ChatModel, ChatRequest, StreamEvent, Usage};
use wink_core::model::{ChangeSource, ChapterKind, ChapterStatus};
use wink_core::workflow::{WorkflowNode, WorkflowNodeKind, WorkflowRunStatus};
use wink_store::{Store, WorkDb};

use crate::builtin;
use crate::{Error, Result};

/// 一次运行里最多产出的章节数：再多就该拆成多次运行，免得一次调用链太长。
pub const MAX_CHAPTERS_PER_RUN: i64 = 30;

/// 运行过程中的事件：界面用它们显示当前进度。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowEvent {
    /// 一步开始或结束时的说明。
    Step {
        /// 这一步在做什么。
        step_text: String,
    },
    /// 进度：已完成步数、总步数与当前说明。
    Progress {
        /// 已完成的步数。
        done: usize,
        /// 总步数。
        total: usize,
        /// 当前说明。
        step_text: String,
    },
}

/// 一次运行的结局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowOutcome {
    /// 运行记录标识。
    pub run_id: Id,
    /// 最终状态。
    pub run_status: WorkflowRunStatus,
    /// 运行摘要。
    pub run_summary: String,
    /// 本次写出的章节数。
    pub chapters_written: usize,
}

/// 章纲规划节点返回的一章。
#[derive(Debug, Clone, Deserialize)]
struct PlannedChapter {
    /// 标题。
    #[serde(default)]
    chapter_title: String,
    /// 章纲。
    #[serde(default)]
    chapter_outline: String,
    /// 细纲。
    #[serde(default)]
    chapter_brief: String,
    /// 情绪。
    #[serde(default)]
    chapter_emotion: String,
    /// 张力值。
    #[serde(default)]
    chapter_tension: Option<i64>,
}

/// 审核节点返回的结论。
#[derive(Debug, Clone, Deserialize)]
struct ReviewVerdict {
    /// `pass` 或 `revise`。
    #[serde(default)]
    verdict: String,
    /// 问题说明。
    #[serde(default)]
    issues: String,
}

/// 运行一条自动化工作流：素材包 → 章纲规划 → 逐章写作 → 审核修订。
/// # Errors
/// 读取作品库、模型调用或解析模型输出失败。出错时运行记录会标为失败。
pub fn run(
    store: &Store,
    work_id: Id,
    workflow_id: Id,
    model_id: Id,
    cancel: &AtomicBool,
    events: &mut dyn FnMut(WorkflowEvent),
) -> Result<WorkflowOutcome> {
    let db = store.open_work(work_id)?;
    let workflow = db
        .workflow(workflow_id)?
        .ok_or_else(|| Error::Format(format!("工作流 {workflow_id} 不存在")))?;
    let nodes: Vec<WorkflowNode> = db
        .workflow_nodes(workflow_id)?
        .into_iter()
        .filter(|node| node.is_enabled)
        .collect();
    let run = db.create_workflow_run(workflow_id)?;
    let mut summary: Vec<String> = Vec::new();
    let model = store
        .model(model_id)?
        .ok_or_else(|| Error::Format(format!("模型 {model_id} 不存在")))?;
    let provider = store
        .provider(model.provider_id)?
        .ok_or_else(|| Error::Format(format!("供应商 {} 不存在", model.provider_id)))?;
    let gateway = wink_ai::Gateway::new(wink_ai::Endpoint::new(
        provider.provider_protocol,
        provider.provider_base_url,
        provider.provider_api_key,
    ));
    let outcome = execute(
        store,
        &db,
        work_id,
        &workflow,
        &nodes,
        model_id,
        &model.model_name,
        &gateway,
        cancel,
        &run.id,
        &mut summary,
        events,
    );
    finish_run(&db, run.id, outcome, &mut summary)
}

/// 用给定的模型实现运行工作流（测试与自定义网关用）。`model_name` 是请求里发送的模型名。
/// # Errors
/// 同 [`run`]。
#[allow(clippy::too_many_arguments)]
pub fn run_with_model(
    store: &Store,
    work_id: Id,
    workflow_id: Id,
    model_id: Id,
    model_name: &str,
    chat_model: &dyn ChatModel,
    cancel: &AtomicBool,
    events: &mut dyn FnMut(WorkflowEvent),
) -> Result<WorkflowOutcome> {
    let db = store.open_work(work_id)?;
    let workflow = db
        .workflow(workflow_id)?
        .ok_or_else(|| Error::Format(format!("工作流 {workflow_id} 不存在")))?;
    let nodes: Vec<WorkflowNode> = db
        .workflow_nodes(workflow_id)?
        .into_iter()
        .filter(|node| node.is_enabled)
        .collect();
    let run = db.create_workflow_run(workflow_id)?;
    let mut summary: Vec<String> = Vec::new();
    let outcome = execute(
        store,
        &db,
        work_id,
        &workflow,
        &nodes,
        model_id,
        model_name,
        chat_model,
        cancel,
        &run.id,
        &mut summary,
        events,
    );
    finish_run(&db, run.id, outcome, &mut summary)
}

/// 把执行结果写进运行记录，失败时标为失败并回传错误。
fn finish_run(
    db: &WorkDb,
    run_id: Id,
    outcome: Result<(WorkflowRunStatus, usize)>,
    summary: &mut Vec<String>,
) -> Result<WorkflowOutcome> {
    let (run_status, chapters_written) = match outcome {
        Ok((status, written)) => (status, written),
        Err(error) => {
            let message = if matches!(&error, Error::Core(wink_core::Error::Cancelled)) {
                "运行被取消。".to_owned()
            } else {
                format!("运行失败：{error}")
            };
            summary.push(message);
            let _ = db.finish_workflow_run(run_id, WorkflowRunStatus::Failed, &summary.join("\n"));
            return Err(error);
        }
    };
    let run_summary = summary.join("\n");
    db.finish_workflow_run(run_id, run_status, &run_summary)?;
    Ok(WorkflowOutcome {
        run_id,
        run_status,
        run_summary,
        chapters_written,
    })
}

/// 执行主体：收集素材、规划章纲、逐章写作、审核修订。返回（最终状态，写出章节数）。
#[allow(clippy::too_many_arguments)]
fn execute(
    store: &Store,
    db: &WorkDb,
    work_id: Id,
    workflow: &wink_core::workflow::Workflow,
    nodes: &[WorkflowNode],
    model_id: Id,
    model_name: &str,
    gateway: &dyn ChatModel,
    cancel: &AtomicBool,
    run_id: &Id,
    summary: &mut Vec<String>,
    events: &mut dyn FnMut(WorkflowEvent),
) -> Result<(WorkflowRunStatus, usize)> {
    let work = store
        .work(work_id)?
        .ok_or_else(|| Error::Format(format!("作品 {work_id} 不存在")))?;
    let materials = collect_materials(db, nodes)?;
    let base_prompt = crate::prompt::assemble(
        agent_of(store, work_id, "orchestrator").as_ref(),
        Some(&work),
        Some(db),
        &crate::prompt::PromptOptions::default(),
    )?;
    let system_prompt = format!(
        "{base_prompt}\n\n# 自动化工作流素材\n\n{}\n\n{}",
        materials,
        builtin::ARBITRATION
    );
    let target_count = workflow.target_chapter_count.clamp(1, MAX_CHAPTERS_PER_RUN) as usize;
    let outline_nodes: Vec<&WorkflowNode> = nodes
        .iter()
        .filter(|node| node.node_kind == WorkflowNodeKind::Outline)
        .collect();
    let write_nodes: Vec<&WorkflowNode> = nodes
        .iter()
        .filter(|node| node.node_kind == WorkflowNodeKind::Write)
        .collect();
    let review_nodes: Vec<&WorkflowNode> = nodes
        .iter()
        .filter(|node| node.node_kind == WorkflowNodeKind::Review)
        .collect();
    let has_outline = !outline_nodes.is_empty();
    let has_write = !write_nodes.is_empty();
    let total_steps = usize::from(has_outline)
        + if has_write { target_count } else { 0 }
        + if has_write && !review_nodes.is_empty() {
            target_count * review_nodes.len()
        } else {
            0
        };
    let mut done = 0usize;
    let log = |summary: &mut Vec<String>, line: String| summary.push(line);
    macro_rules! step {
        ($text:expr) => {{
            let text = $text;
            events(WorkflowEvent::Step {
                step_text: text.clone(),
            });
            events(WorkflowEvent::Progress {
                done,
                total: total_steps,
                step_text: text,
            });
        }};
    }

    if !has_write {
        // 只有素材节点、没有写作节点：素材已经收集好，直接结束并说明。
        let line = "没有启用的正文写作节点，未写出章节。".to_owned();
        log(summary, line.clone());
        step!(line);
        return Ok((WorkflowRunStatus::Completed, 0));
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok((WorkflowRunStatus::Cancelled, 0));
    }

    // 1. 章纲：决定本次写哪几章。
    let planned: Vec<PlannedChapter> = if has_outline {
        let instruction = outline_nodes
            .iter()
            .map(|node| format!("- {}：{}", node.node_title, node.node_content.trim()))
            .collect::<Vec<_>>()
            .join("\n");
        let prompt = format!(
            "请为这部作品规划接下来 {target_count} 章的内容。\n\
             要求：\n\
             - 承接现有章节与故事进度，不重复已经写过的情节。\n\
             - 每章推进主线，章末留下钩子。\n\
             - 只输出 JSON 数组，不要输出解释或代码块标记。\n\
             - 每项格式：{{\"chapter_title\":\"章节标题\",\"chapter_outline\":\"本章要发生什么\",\
             \"chapter_brief\":\"写作时的补充说明\",\"chapter_emotion\":\"情绪\",\"chapter_tension\":0}}\n\
             - chapter_tension 取 0 到 10 的整数。\n\n\
             节点要求：\n{instruction}"
        );
        let reply = ask_model(
            store,
            gateway,
            model_id,
            model_name,
            work_id,
            Some(&system_prompt),
            &prompt,
            0.8,
            cancel,
        )?;
        let mut planned = parse_planned(&reply, target_count)?;
        planned.truncate(target_count);
        let line = format!("章纲规划完成：共 {target_count} 章。");
        log(summary, line.clone());
        done += 1;
        step!(line);
        planned
    } else {
        (0..target_count)
            .map(|i| PlannedChapter {
                chapter_title: format!("第{}章", i + 1),
                chapter_outline: String::new(),
                chapter_brief: String::new(),
                chapter_emotion: String::new(),
                chapter_tension: None,
            })
            .collect()
    };

    // 2. 建章：把本次的章节追加到最后一个卷下面。
    let volume_id = ensure_volume(db, work_id)?;
    let mut chapter_ids: Vec<Id> = Vec::new();
    for chapter in &planned {
        let title = if chapter.chapter_title.trim().is_empty() {
            "未命名章节"
        } else {
            chapter.chapter_title.trim()
        };
        let created = db.create_chapter(Some(volume_id), ChapterKind::Chapter, title, None)?;
        let mut updated = created;
        updated.chapter_outline = chapter.chapter_outline.trim().to_owned();
        updated.chapter_brief = chapter.chapter_brief.trim().to_owned();
        updated.chapter_emotion = chapter.chapter_emotion.trim().to_owned();
        if let Some(tension) = chapter.chapter_tension {
            updated.chapter_tension = tension.clamp(0, 10);
        }
        updated.updated_by = wink_core::Actor::Workflow.label().to_owned();
        db.update_chapter(&updated)?;
        chapter_ids.push(updated.id);
    }

    // 3. 写作：按章逐章写正文。
    let word_count = write_nodes
        .first()
        .map(|node| node.node_word_count.clamp(100, 50_000))
        .unwrap_or(2000);
    let write_instruction = write_nodes
        .iter()
        .map(|node| format!("- {}：{}", node.node_title, node.node_content.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    let writer_system = system_with_agent(store, work_id, &work, db, "writer", &materials)?;
    let mut written_chapters: Vec<Id> = Vec::new();
    let mut last_tail = String::new();
    for (index, chapter_id) in chapter_ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Ok((WorkflowRunStatus::Cancelled, written_chapters.len()));
        }
        let mut chapter = db
            .chapter(*chapter_id)?
            .ok_or_else(|| Error::Format(format!("章节 {chapter_id} 不存在")))?;
        let prompt = format!(
            "请写《{}》的完整正文。\n\
             章纲：{}\n\
             细纲：{}\n\
             目标字数：约 {word_count} 字（允许上下浮动 10%）。\n\
             {}\n\
             {}\n\
             只输出正文，不要输出章节标题、章节号或任何解释。",
            chapter.chapter_title,
            if chapter.chapter_outline.trim().is_empty() {
                "（未提供，按标题与上下文发挥）"
            } else {
                chapter.chapter_outline.trim()
            },
            if chapter.chapter_brief.trim().is_empty() {
                "（无）"
            } else {
                chapter.chapter_brief.trim()
            },
            if last_tail.trim().is_empty() {
                String::new()
            } else {
                format!("上一章结尾（承接它）：\n{}\n", last_tail.trim())
            },
            if write_instruction.trim().is_empty() {
                String::new()
            } else {
                format!("写作要求：\n{write_instruction}")
            }
        );
        let reply = ask_model(
            store,
            gateway,
            model_id,
            model_name,
            work_id,
            Some(&writer_system),
            &prompt,
            0.85,
            cancel,
        )?;
        let content = clean_chapter_body(&reply, &chapter.chapter_title);
        if content.is_empty() {
            return Err(Error::Format(format!(
                "第 {} 章《{}》的正文为空",
                index + 1,
                chapter.chapter_title
            )));
        }
        if !chapter.chapter_content.is_empty() {
            db.add_revision(
                chapter.id,
                &chapter.chapter_title,
                &chapter.chapter_content,
                ChangeSource::Workflow,
            )?;
        }
        chapter.chapter_content = content;
        chapter.chapter_status = ChapterStatus::Draft;
        chapter.updated_by = wink_core::Actor::Workflow.label().to_owned();
        db.update_chapter(&chapter)?;
        last_tail = tail_chars(&chapter.chapter_content, 600);
        written_chapters.push(chapter.id);
        done += 1;
        let line = format!(
            "已写出第 {} 章《{}》（{} 字）",
            index + 1,
            chapter.chapter_title,
            wink_core::text::stats(&chapter.chapter_content).words()
        );
        let _ = db.append_workflow_run_summary(*run_id, &line);
        log(summary, line.clone());
        step!(line);
    }

    // 4. 审核：逐章检查，按需自动修订。
    let review_instruction = review_nodes
        .iter()
        .map(|node| format!("- {}：{}", node.node_title, node.node_content.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    let review_system = system_with_agent(store, work_id, &work, db, "review", &materials)?;
    for node in &review_nodes {
        for (index, chapter_id) in written_chapters.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Ok((WorkflowRunStatus::Cancelled, written_chapters.len()));
            }
            let mut chapter = db
                .chapter(*chapter_id)?
                .ok_or_else(|| Error::Format(format!("章节 {chapter_id} 不存在")))?;
            let prompt = format!(
                "请审核下面这一章正文，核对因果链、人物一致性（动机、性格、说话方式、知情边界）、时间线、\
                 视角与知识边界、世界规则，以及写作规范与限制。\n\
                 章纲：{}\n\
                 {}\n\
                 正文：\n{}\n\n\
                 只输出 JSON：{{\"verdict\":\"pass\" 或 \"revise\",\"issues\":\"发现的问题，没有就填空字符串\"}}",
                chapter.chapter_outline.trim(),
                if review_instruction.trim().is_empty() {
                    String::new()
                } else {
                    format!("审核要求：\n{review_instruction}")
                },
                chapter.chapter_content
            );
            let reply = ask_model(
                store,
                gateway,
                model_id,
                model_name,
                work_id,
                Some(&review_system),
                &prompt,
                0.2,
                cancel,
            )?;
            let verdict = parse_verdict(&reply);
            let needs_fix = verdict.verdict.eq_ignore_ascii_case("revise") || !verdict.issues.trim().is_empty();
            if needs_fix && node.is_auto_fix {
                let fix_prompt = format!(
                    "请根据审核意见修订《{}》的正文。只改有问题的地方，保留其余内容与情节事实。\n\
                     审核意见：{}\n\n\
                     原正文：\n{}\n\n\
                     只输出修订后的完整正文，不要输出标题或解释。",
                    chapter.chapter_title,
                    verdict.issues.trim(),
                    chapter.chapter_content
                );
                let fixed = ask_model(
                    store,
                    gateway,
                    model_id,
                    model_name,
                    work_id,
                    Some(&writer_system),
                    &fix_prompt,
                    0.7,
                    cancel,
                )?;
                let fixed = clean_chapter_body(&fixed, &chapter.chapter_title);
                if !fixed.is_empty() && fixed != chapter.chapter_content {
                    db.add_revision(
                        chapter.id,
                        &chapter.chapter_title,
                        &chapter.chapter_content,
                        ChangeSource::Workflow,
                    )?;
                    chapter.chapter_content = fixed;
                }
                chapter.chapter_status = ChapterStatus::Done;
                chapter.updated_by = wink_core::Actor::Workflow.label().to_owned();
                db.update_chapter(&chapter)?;
                let line = format!(
                    "审核第 {} 章《{}》：已自动修订（{}）",
                    index + 1,
                    chapter.chapter_title,
                    truncate_text(verdict.issues.trim(), 60)
                );
                log(summary, line.clone());
                let _ = db.append_workflow_run_summary(*run_id, &line);
                done += 1;
                step!(line);
            } else if needs_fix {
                let line = format!(
                    "审核第 {} 章《{}》：需修订（{}）",
                    index + 1,
                    chapter.chapter_title,
                    truncate_text(verdict.issues.trim(), 60)
                );
                log(summary, line.clone());
                let _ = db.append_workflow_run_summary(*run_id, &line);
                done += 1;
                step!(line);
            } else {
                chapter.chapter_status = ChapterStatus::Done;
                chapter.updated_by = wink_core::Actor::Workflow.label().to_owned();
                db.update_chapter(&chapter)?;
                let line = format!("审核第 {} 章《{}》：通过", index + 1, chapter.chapter_title);
                log(summary, line.clone());
                let _ = db.append_workflow_run_summary(*run_id, &line);
                done += 1;
                step!(line);
            }
        }
    }
    let _ = store.refresh_word_count(work_id);
    Ok((WorkflowRunStatus::Completed, written_chapters.len()))
}

/// 收集全部启用的素材节点，拼成一段注入系统提示的素材文本。
fn collect_materials(db: &WorkDb, nodes: &[WorkflowNode]) -> Result<String> {
    let mut out = String::new();
    let material_nodes: Vec<&WorkflowNode> = nodes.iter().filter(|node| node.node_kind.is_material()).collect();
    let mut has_characters = false;
    let mut has_settings = false;
    let mut has_details = false;
    for node in &material_nodes {
        let content = node.node_content.trim();
        match node.node_kind {
            WorkflowNodeKind::Character => {
                has_characters = true;
                out.push_str(&format!("## 人物素材（{}）\n\n", node.node_title));
                for character in db.characters()? {
                    let mut line = format!(
                        "- {}（{}｜{}）",
                        character.character_name,
                        empty_as(&character.character_role, "未定位"),
                        empty_as(&character.character_identity, "身份待补")
                    );
                    push_field(&mut line, "动机", &character.character_motive);
                    push_field(&mut line, "性格", &character.character_personality);
                    push_field(&mut line, "说话方式", &character.character_speech);
                    push_field(&mut line, "弧光", &character.character_arc);
                    push_field(&mut line, "知情边界", &character.knowledge_boundary);
                    push_field(&mut line, "当前位置", &character.current_location);
                    push_field(&mut line, "当前情绪", &character.current_emotion);
                    push_field(&mut line, "当前目标", &character.current_goal);
                    out.push_str(&line);
                    out.push('\n');
                }
                if !content.is_empty() {
                    out.push_str(&format!("补充说明：{content}\n"));
                }
                out.push('\n');
            }
            WorkflowNodeKind::Setting => {
                has_settings = true;
                out.push_str(&format!("## 设定元素（{}）\n\n", node.node_title));
                for entity in db.entities()? {
                    let mut line = format!("- [{}] {}", entity.entity_kind.label(), entity.entity_name);
                    push_field(&mut line, "摘要", &entity.entity_summary);
                    push_field(&mut line, "详情", &truncate_text(&entity.entity_detail, 300));
                    out.push_str(&line);
                    out.push('\n');
                }
                if !content.is_empty() {
                    out.push_str(&format!("补充说明：{content}\n"));
                }
                out.push('\n');
            }
            WorkflowNodeKind::Detail => {
                has_details = true;
                out.push_str(&format!("## 细节素材（{}）\n\n", node.node_title));
                for document in db.documents()? {
                    if document.is_folder || document.document_content.trim().is_empty() {
                        continue;
                    }
                    out.push_str(&format!(
                        "### {}\n{}\n\n",
                        document.document_title,
                        truncate_text(document.document_content.trim(), 1200)
                    ));
                }
                if !content.is_empty() {
                    out.push_str(&format!("补充说明：{content}\n\n"));
                }
            }
            WorkflowNodeKind::Rule => {
                out.push_str(&format!("## 写作规范（{}）\n\n", node.node_title));
                for rule in db.rules()? {
                    if rule.is_enabled {
                        out.push_str(&format!("- {}：{}\n", rule.rule_name, rule.rule_content.trim()));
                    }
                }
                if !content.is_empty() {
                    out.push_str(&format!("补充要求：{content}\n"));
                }
                out.push('\n');
            }
            WorkflowNodeKind::Constraint => {
                out.push_str(&format!("## 限制条件（{}）\n\n", node.node_title));
                if content.is_empty() {
                    out.push_str("- 无额外限制。\n\n");
                } else {
                    out.push_str(&format!("{}\n\n", content));
                }
            }
            _ => {}
        }
    }
    // 没配人物、设定、细节素材节点时，给一份最简资料，免得模型对作品一无所知。
    if !has_characters || !has_settings || !has_details {
        let outline = db.outline()?;
        if out.is_empty() {
            out.push_str("## 作品资料\n\n");
        }
        if !has_characters {
            let names: Vec<String> = db
                .characters()?
                .iter()
                .map(|character| {
                    format!(
                        "{}（{}）",
                        character.character_name,
                        empty_as(&character.character_role, "未定位")
                    )
                })
                .collect();
            if !names.is_empty() {
                out.push_str(&format!("人物：{}\n", names.join("、")));
            }
        }
        if !has_settings {
            let names: Vec<String> = db
                .entities()?
                .iter()
                .map(|entity| format!("[{}] {}", entity.entity_kind.label(), entity.entity_name))
                .collect();
            if !names.is_empty() {
                out.push_str(&format!("设定：{}\n", names.join("、")));
            }
        }
        if !has_details {
            let titles: Vec<String> = db
                .documents()?
                .iter()
                .filter(|document| !document.is_folder)
                .map(|document| document.document_title.clone())
                .collect();
            if !titles.is_empty() {
                out.push_str(&format!("设定文档：{}\n", titles.join("、")));
            }
        }
        let mut outline_line = String::new();
        push_field(&mut outline_line, "核心前提", &outline.outline_premise);
        push_field(&mut outline_line, "主线目标", &outline.outline_goal);
        push_field(&mut outline_line, "核心冲突", &outline.outline_conflict);
        push_field(&mut outline_line, "赌注", &outline.outline_stakes);
        push_field(&mut outline_line, "结局兑现", &outline.outline_payoff);
        if !outline_line.is_empty() {
            out.push_str(&format!("大纲：{}\n", outline_line.trim_start_matches("- ")));
        }
        out.push('\n');
    }
    Ok(out.trim().to_owned())
}

/// 用指定内置人格组装系统提示，并追加本次的素材包。
fn system_with_agent(
    store: &Store,
    work_id: Id,
    work: &wink_core::model::Work,
    db: &WorkDb,
    slug: &str,
    materials: &str,
) -> Result<String> {
    let agent = agent_of(store, work_id, slug);
    let base = crate::prompt::assemble(
        agent.as_ref(),
        Some(work),
        Some(db),
        &crate::prompt::PromptOptions::default(),
    )?;
    Ok(format!(
        "{base}\n\n# 自动化工作流素材\n\n{materials}\n\n{}",
        builtin::ARBITRATION
    ))
}

/// 按内置标识取人格；作品级同名人格优先。
fn agent_of(store: &Store, work_id: Id, slug: &str) -> Option<wink_core::ai::Agent> {
    store
        .agents(Some(work_id))
        .ok()?
        .into_iter()
        .find(|agent| agent.agent_slug == slug && agent.is_enabled)
}

/// 调一次模型，把流里的文字拼成完整回复，并记一条用量。
#[allow(clippy::too_many_arguments)]
fn ask_model(
    store: &Store,
    gateway: &dyn ChatModel,
    model_id: Id,
    model_name: &str,
    work_id: Id,
    system_prompt: Option<&str>,
    user_prompt: &str,
    temperature: f32,
    cancel: &AtomicBool,
) -> Result<String> {
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Core(wink_core::Error::Cancelled));
    }
    let model = store
        .model(model_id)?
        .ok_or_else(|| Error::Format(format!("模型 {model_id} 不存在")))?;
    let mut request = ChatRequest::new(model_name.to_owned(), vec![ChatMessage::user(user_prompt)]);
    if let Some(system_prompt) = system_prompt {
        request = request.system_prompt(system_prompt);
    }
    request.sampling_temperature = Some(temperature);
    let mut streamed = String::new();
    let result = gateway.stream(&request, cancel, &mut |event| {
        if let StreamEvent::Text(chunk) = event {
            streamed.push_str(&chunk);
        }
    })?;
    if let Some(token_usage) = result.token_usage {
        let _ = store.record_usage(&UsageRecord {
            id: 0,
            work_id: Some(work_id),
            session_id: None,
            provider_id: model.provider_id,
            model_id: model.id,
            usage_feature: Feature::Workflow,
            token_usage,
            created_at: wink_core::now_ms(),
        });
    } else {
        let _ = store.record_usage(&UsageRecord {
            id: 0,
            work_id: Some(work_id),
            session_id: None,
            provider_id: model.provider_id,
            model_id: model.id,
            usage_feature: Feature::Workflow,
            token_usage: Usage::default(),
            created_at: wink_core::now_ms(),
        });
    }
    let text = if result.reply_message.message_content.trim().is_empty() {
        streamed
    } else {
        result.reply_message.message_content
    };
    Ok(text.trim().to_owned())
}

/// 解析章纲规划：从模型回复里取出 JSON 数组；解析失败时报错。
fn parse_planned(reply: &str, target_count: usize) -> Result<Vec<PlannedChapter>> {
    let cleaned = strip_code_fence(reply);
    let start = cleaned
        .find('[')
        .ok_or_else(|| Error::Format("章纲规划的输出里没有 JSON 数组".to_owned()))?;
    let end = cleaned
        .rfind(']')
        .filter(|end| *end > start)
        .ok_or_else(|| Error::Format("章纲规划的输出里 JSON 数组不完整".to_owned()))?;
    let parsed: Vec<PlannedChapter> = serde_json::from_str(&cleaned[start..=end])
        .map_err(|error| Error::Format(format!("章纲规划的输出不是合法 JSON：{error}")))?;
    if parsed.is_empty() {
        return Err(Error::Format("章纲规划没有返回任何章节".to_owned()));
    }
    let mut out = parsed;
    out.truncate(target_count.max(1));
    Ok(out)
}

/// 解析审核结论：优先按 JSON 读，读不出来时按关键词兜底。
fn parse_verdict(reply: &str) -> ReviewVerdict {
    let cleaned = strip_code_fence(reply);
    if let (Some(start), Some(end)) = (cleaned.find('{'), cleaned.rfind('}'))
        && end > start
        && let Ok(verdict) = serde_json::from_str::<ReviewVerdict>(&cleaned[start..=end])
    {
        return verdict;
    }
    let lowered = cleaned.to_lowercase();
    if lowered.contains("revise") || cleaned.contains("需修订") || cleaned.contains("阻塞") {
        ReviewVerdict {
            verdict: "revise".to_owned(),
            issues: cleaned,
        }
    } else {
        ReviewVerdict {
            verdict: "pass".to_owned(),
            issues: String::new(),
        }
    }
}

/// 去掉模型回复首尾的代码块标记。
fn strip_code_fence(text: &str) -> String {
    let trimmed = text.trim();
    let without_open = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed);
    without_open
        .strip_suffix("```")
        .unwrap_or(without_open)
        .trim()
        .to_owned()
}

/// 清洗模型写出的正文：去掉代码块标记与重复的章节标题行。
fn clean_chapter_body(reply: &str, chapter_title: &str) -> String {
    let mut body = strip_code_fence(reply);
    if let Some((first, rest)) = body.split_once('\n') {
        let first_trimmed = first.trim().trim_start_matches('#').trim();
        let looks_like_heading = !rest.trim().is_empty()
            && (first_trimmed == chapter_title.trim()
                || (first_trimmed.chars().count() <= 30
                    && (first_trimmed.starts_with("第") || first_trimmed.starts_with("Chapter"))
                    && first_trimmed
                        .chars()
                        .any(|c| c.is_ascii_digit() || "一二三四五六七八九十".contains(c))));
        if looks_like_heading {
            body = rest.trim().to_owned();
        }
    }
    body.trim().to_owned()
}

/// 保证作品里至少有一个卷，返回最后一个卷的标识。
fn ensure_volume(db: &WorkDb, _work_id: Id) -> Result<Id> {
    let chapters = db.chapters()?;
    if let Some(volume) = chapters.iter().rev().find(|c| c.chapter_kind == ChapterKind::Volume) {
        return Ok(volume.id);
    }
    let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None)?;
    Ok(volume.id)
}

/// 往一行素材里追加一个「字段：值」，值为空时跳过。
fn push_field(line: &mut String, label: &str, value: &str) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if !line.is_empty() && !line.ends_with('（') && !line.ends_with('：') {
        line.push('；');
    }
    line.push_str(label);
    line.push('：');
    line.push_str(value);
}

/// 空串时用占位文本。
fn empty_as<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    }
}

/// 截取文本开头 `max` 个字符；超出时加省略号。
fn truncate_text(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max).collect();
    out.push('…');
    out
}

/// 截取文本结尾 `max` 个字符；超出时前面加省略号。
fn tail_chars(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    let count = trimmed.chars().count();
    if count <= max {
        return trimmed.to_owned();
    }
    let skip = count - max;
    format!("…{}", trimmed.chars().skip(skip).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_helpers_hold_their_contract() {
        let planned = parse_planned(
            "```json\n[{\"chapter_title\":\"下山\",\"chapter_outline\":\"主角离开师门\",\"chapter_tension\":6}]\n```",
            3,
        )
        .unwrap();
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].chapter_title, "下山");
        assert_eq!(planned[0].chapter_tension, Some(6));
        assert!(parse_planned("没有数组", 1).is_err());

        let verdict = parse_verdict("{\"verdict\":\"revise\",\"issues\":\"时间线冲突\"}");
        assert_eq!(verdict.verdict, "revise");
        assert_eq!(verdict.issues, "时间线冲突");
        assert_eq!(parse_verdict("结论：通过").verdict, "pass");
        assert_eq!(parse_verdict("结论：需修订").verdict, "revise");

        assert_eq!(
            clean_chapter_body("第一章 下山\n\n林渊走出山门。", "第一章 下山"),
            "林渊走出山门。"
        );
        assert_eq!(clean_chapter_body("```\n正文\n```", "标题"), "正文");
        assert_eq!(tail_chars("一二三四五", 3), "…三四五");
        assert_eq!(truncate_text("一二三四五", 3), "一二三…");
    }
}
