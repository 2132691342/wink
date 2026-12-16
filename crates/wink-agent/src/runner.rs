//! 工具循环：模型请求工具 → 权限检查 → 执行 → 把结果交回模型，直到得出最终回复。
//! [`run_turn`] 一次只跑一轮用户输入，直到模型不再请求工具、达到工具轮数上限，或被取消。
//! 每一步通过 [`RunEvent`] 送给调用方（界面）；模型、权限规则和审批应答者都由调用方传入。

use std::sync::atomic::{AtomicBool, Ordering};

use wink_core::ai::{Feature, UsageRecord};
use wink_core::chat::{ChatMessage, ChatModel, ChatRequest, StreamEvent, ToolCall, ToolSpec, Usage};
use wink_core::{Id, now_ms};
use wink_store::{Store, WorkDb};

use crate::permission::{self, ApprovalRequest, Responder};
use crate::tools::{self, ToolContext, ToolError};
use crate::{Error, Result};

/// 循环为什么停下。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// 模型给出了最终回复。
    Reply,
    /// 工具轮数用完：模型还在请求工具，最后一轮的调用没有执行。
    MaxRounds,
    /// 被取消。
    Cancelled,
}

/// 运行中发生的事。
#[derive(Debug, Clone, PartialEq)]
pub enum RunEvent {
    /// 模型开始回复这一轮。
    ModelStart {
        /// 第几轮模型调用，从 1 起。
        round: u32,
    },
    /// 一段正文增量。
    Text(String),
    /// 一段思考内容增量。
    Reasoning(String),
    /// 模型请求了一次工具调用。
    ToolCall {
        /// 调用内容。
        call: ToolCall,
    },
    /// 工具被放行，正在执行。
    ToolStart {
        /// 工具调用标识。
        call_id: String,
        /// 工具名。
        tool_name: String,
        /// 一句话：这次调用要做什么。
        summary: String,
    },
    /// 工具执行完了。
    ToolEnd {
        /// 工具调用标识。
        call_id: String,
        /// 工具名。
        tool_name: String,
        /// 是否成功。
        ok: bool,
        /// 返回给模型的内容。
        output: String,
    },
    /// 需要用户审批。
    Approval(ApprovalRequest),
    /// 工具被拒绝（用户拒绝或规则拒绝）。
    ToolDenied {
        /// 工具调用标识。
        call_id: String,
        /// 工具名。
        tool_name: String,
        /// 拒绝的原因。
        reason: String,
    },
    /// 整个循环结束。
    Finished {
        /// 为什么停下。
        stop: Stop,
    },
}

/// 一轮对话的配置。
#[derive(Debug, Clone)]
pub struct TurnConfig {
    /// 模型名。
    pub model_name: String,
    /// 系统提示。
    pub system_prompt: String,
    /// 温度。
    pub sampling_temperature: Option<f32>,
    /// 输出 token 上限。
    pub max_output_tokens: Option<u32>,
    /// 推理强度。
    pub reasoning_effort: Option<wink_core::chat::ReasoningEffort>,
    /// 最多执行多少轮工具（防止模型空转）。
    pub max_tool_rounds: u32,
    /// 功能归类，用于用量统计。
    pub usage_feature: Feature,
    /// 工具白名单；空表示允许全部。
    pub tool_allowlist: Vec<String>,
    /// 是否允许联网。
    pub allow_web: bool,
}

impl Default for TurnConfig {
    fn default() -> TurnConfig {
        TurnConfig {
            model_name: String::new(),
            system_prompt: String::new(),
            sampling_temperature: None,
            max_output_tokens: None,
            reasoning_effort: None,
            max_tool_rounds: 12,
            usage_feature: Feature::Chat,
            tool_allowlist: Vec::new(),
            allow_web: false,
        }
    }
}

/// 一轮对话的结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TurnOutput {
    /// 模型最终的回复。
    pub reply_message: ChatMessage,
    /// 为什么停下。
    pub stop: Stop,
    /// 本轮新增的消息（含每一步的工具调用与工具结果），按顺序追加到会话历史。
    pub new_messages: Vec<ChatMessage>,
    /// 本轮所有模型调用的用量合计。
    pub total_usage: Usage,
    /// 执行过的工具名，按顺序。
    pub tools_used: Vec<String>,
}

/// 跑一轮对话。`history` 是本轮之前的会话消息；`events` 收到每一步；`responder` 在需要审批时被询问。
/// # Errors
/// 模型调用失败。
#[allow(clippy::too_many_arguments)]
pub fn run_turn(
    store: &Store,
    work: Option<&WorkDb>,
    session_id: Option<Id>,
    model: &dyn ChatModel,
    provider_id: Id,
    model_id: Id,
    config: &TurnConfig,
    history: &[ChatMessage],
    cancel: &AtomicBool,
    responder: &mut dyn Responder,
    events: &mut dyn FnMut(RunEvent),
    mut record_usage: impl FnMut(UsageRecord),
) -> Result<TurnOutput> {
    let mut defs = tools::all();
    if let Some(db) = work {
        defs.extend(tools::skill_tools(&db.skills()?));
    }
    let defs = crate::prompt::filter_tools(defs, &config.tool_allowlist);
    let specs: Vec<ToolSpec> = defs.iter().map(|def| def.tool_spec.clone()).collect();
    let rules = store.tool_permissions()?;

    let mut messages: Vec<ChatMessage> = history.to_vec();
    let mut new_messages: Vec<ChatMessage> = Vec::new();
    let mut total = Usage::default();
    let mut tools_used = Vec::new();
    let work_id = work.map(WorkDb::work_id);

    for round in 1..=config.max_tool_rounds.max(1) {
        if cancel.load(Ordering::Relaxed) {
            return Ok(finish(Stop::Cancelled, new_messages, total, tools_used));
        }
        events(RunEvent::ModelStart { round });
        let request = ChatRequest {
            model_name: config.model_name.clone(),
            chat_messages: messages.clone(),
            system_prompt: Some(config.system_prompt.clone()),
            tool_specs: specs.clone(),
            sampling_temperature: config.sampling_temperature,
            max_output_tokens: config.max_output_tokens,
            reasoning_effort: config.reasoning_effort,
        };
        let result = model.stream(&request, cancel, &mut |event| match event {
            StreamEvent::Text(chunk) => events(RunEvent::Text(chunk)),
            StreamEvent::Reasoning(chunk) => events(RunEvent::Reasoning(chunk)),
            StreamEvent::ToolCall(call) => events(RunEvent::ToolCall { call }),
            StreamEvent::Usage(_) => {}
        });
        let result = match result {
            Ok(result) => result,
            Err(wink_core::Error::Cancelled) => return Ok(finish(Stop::Cancelled, new_messages, total, tools_used)),
            Err(error) => return Err(Error::Core(error)),
        };
        if let Some(usage) = result.token_usage {
            total.add(&usage);
            record_usage(UsageRecord {
                id: 0,
                work_id,
                session_id,
                provider_id,
                model_id,
                usage_feature: config.usage_feature,
                token_usage: usage,
                created_at: now_ms(),
            });
        }
        let reply = result.reply_message;
        messages.push(reply.clone());
        new_messages.push(reply.clone());

        if reply.tool_calls.is_empty() {
            events(RunEvent::Finished { stop: Stop::Reply });
            return Ok(TurnOutput {
                reply_message: reply,
                stop: Stop::Reply,
                new_messages,
                total_usage: total,
                tools_used,
            });
        }

        let Some(db) = work else {
            // 没有打开作品时无法执行写入类工具：如实告诉模型，让它给出不依赖工具的回复。
            for call in &reply.tool_calls {
                let message = ChatMessage::tool(
                    &call.tool_call_id,
                    &call.tool_name,
                    "当前没有打开的作品，无法执行工具。请直接回复，不要再请求工具。",
                );
                messages.push(message.clone());
                new_messages.push(message);
            }
            continue;
        };
        let ctx = ToolContext {
            global_store: store,
            work_db: db,
            session_id,
            allow_web: config.allow_web,
        };
        for call in &reply.tool_calls {
            if cancel.load(Ordering::Relaxed) {
                return Ok(finish(Stop::Cancelled, new_messages, total, tools_used));
            }
            let (output, executed) = run_one_call(&ctx, &defs, &rules, call, work_id, session_id, responder, events)?;
            if executed {
                tools_used.push(call.tool_name.clone());
            }
            let message = ChatMessage::tool(&call.tool_call_id, &call.tool_name, output);
            messages.push(message.clone());
            new_messages.push(message);
        }
    }

    events(RunEvent::Finished { stop: Stop::MaxRounds });
    Ok(finish(Stop::MaxRounds, new_messages, total, tools_used))
}

/// 执行一次工具调用：解析参数、查权限、必要时审批、执行。返回（给模型看的文本，是否真的执行了）。
#[allow(clippy::too_many_arguments)]
fn run_one_call(
    ctx: &ToolContext<'_>,
    defs: &[tools::ToolDef],
    rules: &[wink_core::ai::ToolPermission],
    call: &ToolCall,
    work_id: Option<Id>,
    session_id: Option<Id>,
    responder: &mut dyn Responder,
    events: &mut dyn FnMut(RunEvent),
) -> Result<(String, bool)> {
    let Some(def) = defs.iter().find(|def| def.tool_name() == call.tool_name) else {
        events(RunEvent::ToolEnd {
            call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            ok: false,
            output: "未知工具".to_owned(),
        });
        return Ok((format!("没有名为 {} 的工具。", call.tool_name), false));
    };
    let args: serde_json::Value = if call.tool_arguments.trim().is_empty() {
        serde_json::json!({})
    } else {
        match serde_json::from_str(&call.tool_arguments) {
            Ok(args) => args,
            Err(error) => {
                let output = format!("参数不是合法的 JSON：{error}。请重新发起这次调用。");
                events(RunEvent::ToolEnd {
                    call_id: call.tool_call_id.clone(),
                    tool_name: call.tool_name.clone(),
                    ok: false,
                    output: output.clone(),
                });
                return Ok((output, false));
            }
        }
    };
    let mut decision = permission::resolve(rules, def, work_id, session_id);
    if decision == wink_core::ai::Permission::Ask {
        let request = ApprovalRequest {
            tool_call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            tool_effect: def.tool_effect,
            approval_summary: def.describe(&args),
            tool_arguments: args.clone(),
        };
        events(RunEvent::Approval(request.clone()));
        let answer = responder.ask(&request);
        if answer.allowed() {
            permission::remember(ctx.global_store, answer, &call.tool_name, work_id, session_id)?;
            decision = wink_core::ai::Permission::Allow;
        } else {
            decision = wink_core::ai::Permission::Deny;
        }
    }
    if decision == wink_core::ai::Permission::Deny {
        events(RunEvent::ToolDenied {
            call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            reason: "用户拒绝了这次操作".to_owned(),
        });
        return Ok((
            "用户拒绝了这次操作。不要重试同一个调用；说明你需要什么，或给出不需要它的方案。".to_owned(),
            false,
        ));
    }

    events(RunEvent::ToolStart {
        call_id: call.tool_call_id.clone(),
        tool_name: call.tool_name.clone(),
        summary: def.describe(&args),
    });
    let (output, ok) = match tools::execute(&call.tool_name, &args, ctx) {
        Ok(output) => (output, true),
        Err(ToolError::Denied) => ("这个操作被禁用。".to_owned(), false),
        Err(error) => (format!("执行失败：{error}"), false),
    };
    events(RunEvent::ToolEnd {
        call_id: call.tool_call_id.clone(),
        tool_name: call.tool_name.clone(),
        ok,
        output: output.clone(),
    });
    Ok((output, true))
}

fn finish(stop: Stop, new_messages: Vec<ChatMessage>, total_usage: Usage, tools_used: Vec<String>) -> TurnOutput {
    let reply_message = new_messages
        .iter()
        .rev()
        .find(|message| message.message_role == wink_core::chat::ChatRole::Assistant)
        .cloned()
        .unwrap_or_else(|| ChatMessage::assistant(""));
    TurnOutput {
        reply_message,
        stop,
        new_messages,
        total_usage,
        tools_used,
    }
}
