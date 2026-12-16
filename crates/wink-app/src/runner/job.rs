//! 任务的调度：按任务种类分派，以及会话历史、模型与网关的准备。

use std::sync::atomic::AtomicBool;

use wink_core::Id;
use wink_core::chat::{ChatMessage, ToolCall};
use wink_store::{Paths, Store};

use super::{
    Job, JobError, JobResultOf, ROOT, action, chat, chronicle, dream, extract_memory, fetch_models, files, run_workflow,
};

/// 模型网关：按模型标识取供应商与协议。
pub(super) fn gateway(store: &Store, model_id: Id) -> JobResultOf<wink_ai::Gateway> {
    let model = store
        .model(model_id)?
        .ok_or_else(|| JobError::NotFound(format!("模型 {model_id}")))?;
    let provider = store
        .provider(model.provider_id)?
        .ok_or_else(|| JobError::NotFound(format!("供应商 {}", model.provider_id)))?;
    if !provider.is_enabled {
        return Err(JobError::Provider(wink_ai::Error::Config(format!(
            "供应商「{}」已停用",
            provider.provider_name
        ))));
    }
    Ok(wink_ai::Gateway::new(wink_ai::Endpoint::new(
        provider.provider_protocol,
        provider.provider_base_url,
        provider.provider_api_key,
    )))
}

/// 在后台线程上执行任务。
pub(super) fn execute(job: &Job, cancel: &AtomicBool) -> JobResultOf<()> {
    let root = ROOT.get().cloned().unwrap_or_else(Paths::default_root);
    let store = Store::open(Paths::new(root))?;
    match job {
        Job::Chat {
            work,
            session,
            agent,
            model,
            allowlist,
        } => chat(&store, *work, *session, *agent, *model, allowlist, cancel),
        Job::Action {
            work,
            chapter,
            kind,
            input,
            model,
            strength,
        } => action(&store, *work, *chapter, *kind, input, *model, *strength, cancel),
        Job::Chronicle { work, chapter, model } => chronicle(&store, *work, *chapter, *model, cancel),
        Job::ExtractMemory { work, session, model } => extract_memory(&store, *work, *session, *model, cancel),
        Job::Dream { model } => dream(&store, *model, cancel),
        Job::FetchModels { provider } => fetch_models(&store, *provider),
        Job::ImportTxt { path } => files::import_txt(&store, path),
        Job::ImportSkillGit { work, repo, subdir } => files::import_skill_git(&store, *work, repo, subdir),
        Job::ImportSkillDir { work, path } => files::import_skill_dir(&store, *work, path),
        Job::Export { work, path, options } => files::export(&store, *work, path, options),
        Job::Workflow { work, workflow, model } => run_workflow(&store, *work, *workflow, *model, cancel),
    }
}

/// 按标识取模型，找不到时返回错误。
pub fn model_of(store: &Store, model_id: Id) -> JobResultOf<wink_core::ai::Model> {
    store
        .model(model_id)?
        .ok_or_else(|| JobError::NotFound(format!("模型 {model_id}")))
}

/// 把会话里存着的消息换成模型的消息。工具结果只在对应的工具调用仍在时才带上，
/// 否则供应商会拒绝这组消息。
pub fn history(messages: &[wink_core::ai::Message]) -> Vec<ChatMessage> {
    let mut out: Vec<ChatMessage> = Vec::new();
    let mut answered: Vec<&str> = Vec::new();
    for message in messages.iter().rev() {
        if message.message_role == "tool"
            && let Some(id) = &message.tool_call_id
        {
            answered.push(id);
        }
    }
    for message in messages {
        match message.message_role.as_str() {
            "user" if !message.message_content.trim().is_empty() => {
                out.push(ChatMessage::user(&message.message_content))
            }
            "assistant" => {
                let calls: Vec<ToolCall> = serde_json::from_str(&message.message_tool_calls).unwrap_or_default();
                let calls: Vec<ToolCall> = calls
                    .into_iter()
                    .filter(|call| answered.contains(&call.tool_call_id.as_str()))
                    .collect();
                if !message.message_content.trim().is_empty() || !calls.is_empty() {
                    let mut item = ChatMessage::assistant(&message.message_content);
                    item.tool_calls = calls;
                    out.push(item);
                }
            }
            "tool" if !message.message_content.trim().is_empty() => {
                let id = message.tool_call_id.clone().unwrap_or_default();
                if out
                    .iter()
                    .any(|item| item.tool_calls.iter().any(|call| call.tool_call_id == id))
                {
                    out.push(ChatMessage::tool(
                        id,
                        message.speaker_name.clone().unwrap_or_default(),
                        &message.message_content,
                    ));
                }
            }
            _ => {}
        }
    }
    out
}
