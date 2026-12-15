//! 章节定稿后的写后事实提取。

use std::sync::atomic::AtomicBool;

use wink_agent::runner::TurnConfig;
use wink_core::Id;
use wink_core::chat::ChatMessage;
use wink_store::Store;

use super::{ChannelResponder, JobError, JobResult, JobResultOf, deliver, gateway, model_of};

/// 章节定稿后的写后事实提取。
pub(super) fn chronicle(store: &Store, work_id: Id, chapter: Id, model_id: Id, cancel: &AtomicBool) -> JobResultOf<()> {
    let db = store.open_work(work_id)?;
    let model = model_of(store, model_id)?;
    let gateway = gateway(store, model_id)?;
    let agents = store.agents(Some(work_id))?;
    let agent = agents.iter().find(|agent| agent.agent_slug == "chronicler").cloned();
    let work = store.work(work_id)?;
    let system = wink_agent::prompt::assemble(
        agent.as_ref(),
        work.as_ref(),
        Some(&db),
        &wink_agent::prompt::PromptOptions::default(),
    )?;
    let text = db
        .chapter(chapter)?
        .ok_or_else(|| JobError::NotFound(format!("章节 {chapter}")))?;
    let config = TurnConfig {
        model_name: model.model_name.clone(),
        system_prompt: system,
        max_tool_rounds: 6,
        usage_feature: wink_core::ai::Feature::Assistant,
        ..TurnConfig::default()
    };
    let prompt = format!(
        "章节《{}》已经定稿。请按「长篇连续性」技能的要求，从下面的正文里提取硬事实：用 story_state_add 记一份快照，\
         同步更新人物档案的故事状态、关系与伏笔。只提取正文里明确写出的事实，不改写正文。\n\n{}",
        text.chapter_title, text.chapter_content
    );
    let mut responder = ChannelResponder;
    let output = wink_agent::run_turn(
        store,
        Some(&db),
        None,
        &gateway,
        model.provider_id,
        model_id,
        &config,
        &[ChatMessage::user(prompt)],
        cancel,
        &mut responder,
        &mut |_| {},
        |_| {},
    );
    let output = output?;
    deliver(JobResult::Chronicled {
        chapter,
        summary: output.reply_message.message_content,
    });
    Ok(())
}
