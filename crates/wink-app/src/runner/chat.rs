//! 一轮对话：组装系统提示与工具循环，把流式增量、工具步骤与结果送回界面。

use std::sync::atomic::AtomicBool;

use wink_agent::runner::{RunEvent, TurnConfig};
use wink_core::Id;

use super::{ChannelResponder, JobError, JobResult, JobResultOf, deliver, gateway, history, model_of};
use wink_store::Store;

#[allow(clippy::too_many_arguments)]
/// 跑一轮对话（工具循环）并把结果送回界面。
pub(super) fn chat(
    store: &Store,
    work_id: Id,
    session: Id,
    agent_id: Option<Id>,
    model_id: Id,
    allowlist: &[String],
    cancel: &AtomicBool,
) -> JobResultOf<()> {
    let db = store.open_work(work_id)?;
    let work = store
        .work(work_id)?
        .ok_or_else(|| JobError::NotFound(format!("作品 {work_id}")))?;
    let model = model_of(store, model_id)?;
    let agents = store.agents(Some(work_id))?;
    let agent = agent_id
        .and_then(|id| agents.iter().find(|agent| agent.id == id))
        .or_else(|| {
            agents
                .iter()
                .find(|agent| agent.agent_slug == "orchestrator" && agent.is_enabled)
        })
        .or_else(|| agents.iter().find(|agent| agent.is_enabled))
        .cloned();
    let system = wink_agent::prompt::assemble(
        agent.as_ref(),
        Some(&work),
        Some(&db),
        &wink_agent::prompt::PromptOptions::default(),
    )?;
    let config = TurnConfig {
        model_name: model.model_name.clone(),
        system_prompt: system,
        sampling_temperature: Some(0.8),
        max_tool_rounds: 12,
        usage_feature: wink_core::ai::Feature::Chat,
        tool_allowlist: allowlist.to_vec(),
        allow_web: store.setting("web.enabled")?.as_deref() == Some("1"),
        ..TurnConfig::default()
    };
    let gateway = gateway(store, model_id)?;
    let mut responder = ChannelResponder;
    let mut text = String::new();
    let mut reasoning = String::new();
    let output = wink_agent::run_turn(
        store,
        Some(&db),
        Some(session),
        &gateway,
        model.provider_id,
        model_id,
        &config,
        &history(&db.messages(session)?),
        cancel,
        &mut responder,
        &mut |event| match event {
            RunEvent::Text(chunk) => {
                text.push_str(&chunk);
                if text.chars().count() >= 24 {
                    let text = std::mem::take(&mut text);
                    deliver(JobResult::Delta {
                        session,
                        text,
                        reasoning: String::new(),
                    });
                }
            }
            RunEvent::Reasoning(chunk) => {
                reasoning.push_str(&chunk);
                if reasoning.chars().count() >= 48 {
                    let reasoning = std::mem::take(&mut reasoning);
                    deliver(JobResult::Delta {
                        session,
                        text: String::new(),
                        reasoning,
                    });
                }
            }
            RunEvent::ToolStart { tool_name, summary, .. } => {
                deliver(JobResult::ToolStep {
                    session,
                    tool: tool_name,
                    summary,
                    ok: None,
                });
            }
            RunEvent::ToolEnd { tool_name, ok, .. } => {
                deliver(JobResult::ToolStep {
                    session,
                    tool: tool_name,
                    summary: String::new(),
                    ok: Some(ok),
                });
            }
            _ => {}
        },
        |record| {
            let _ = store.record_usage(&record);
        },
    );
    if !text.is_empty() || !reasoning.is_empty() {
        deliver(JobResult::Delta {
            session,
            text,
            reasoning,
        });
    }
    let output = output?;
    deliver(JobResult::Chat {
        session,
        messages: output.new_messages,
        reply: output.reply_message.message_content,
        usage: output.total_usage,
        tools: output.tools_used,
    });
    Ok(())
}
