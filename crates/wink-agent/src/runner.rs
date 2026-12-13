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
    let specs: Vec<ToolSpec> = defs.iter().map(|def| def.spec.clone()).collect();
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
            store,
            work: db,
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
            call_id: call.tool_call_id.clone(),
            tool_name: call.tool_name.clone(),
            effect: def.effect,
            summary: def.describe(&args),
            arguments: args.clone(),
        };
        events(RunEvent::Approval(request.clone()));
        let answer = responder.ask(&request);
        if answer.allowed() {
            permission::remember(ctx.store, answer, &call.tool_name, work_id, session_id)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permission::ApprovalDecision;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use wink_core::chat::ChatResult;
    use wink_core::model::ChapterKind;
    use wink_store::Paths;

    /// 按剧本依次回复的假模型。
    struct Scripted {
        replies: Mutex<VecDeque<ChatResult>>,
        requests: Mutex<Vec<ChatRequest>>,
        fail_after: usize,
    }

    impl Scripted {
        fn new(replies: Vec<ChatResult>) -> Scripted {
            Scripted {
                replies: Mutex::new(replies.into()),
                requests: Mutex::new(Vec::new()),
                fail_after: usize::MAX,
            }
        }

        fn requests(&self) -> Vec<ChatRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl ChatModel for Scripted {
        fn stream(
            &self,
            request: &ChatRequest,
            cancel: &AtomicBool,
            sink: &mut dyn FnMut(StreamEvent),
        ) -> wink_core::Result<ChatResult> {
            if cancel.load(Ordering::Relaxed) {
                return Err(wink_core::Error::Cancelled);
            }
            self.requests.lock().unwrap().push(request.clone());
            if self.requests.lock().unwrap().len() > self.fail_after {
                return Err(wink_core::Error::Provider("模拟的供应商故障".to_owned()));
            }
            let reply = self.replies.lock().unwrap().pop_front().expect("剧本用完了");
            if !reply.reply_message.message_content.is_empty() {
                sink(StreamEvent::Text(reply.reply_message.message_content.clone()));
            }
            for call in &reply.reply_message.tool_calls {
                sink(StreamEvent::ToolCall(call.clone()));
            }
            if let Some(usage) = reply.token_usage {
                sink(StreamEvent::Usage(usage));
            }
            Ok(reply)
        }

        fn list_models(&self) -> wink_core::Result<Vec<String>> {
            Ok(vec!["test-model".to_owned()])
        }
    }

    fn reply(content: &str) -> ChatResult {
        ChatResult {
            reply_message: ChatMessage::assistant(content),
            token_usage: None,
        }
    }

    fn tool_reply(calls: Vec<(&str, &str, &str)>) -> ChatResult {
        ChatResult {
            reply_message: ChatMessage {
                message_role: wink_core::chat::ChatRole::Assistant,
                message_content: String::new(),
                reasoning_content: None,
                tool_calls: calls
                    .into_iter()
                    .map(|(call_id, tool_name, tool_arguments)| ToolCall {
                        tool_call_id: call_id.to_owned(),
                        tool_name: tool_name.to_owned(),
                        tool_arguments: tool_arguments.to_owned(),
                    })
                    .collect(),
                tool_call_id: None,
                tool_name: None,
            },
            token_usage: Some(Usage {
                input_tokens: 10,
                output_tokens: 5,
                ..Usage::default()
            }),
        }
    }

    struct Fixture {
        store: Store,
        db: WorkDb,
        root: std::path::PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn fixture() -> Fixture {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-runner-test-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
        db.create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
            .unwrap();
        Fixture { store, db, root }
    }

    fn config() -> TurnConfig {
        TurnConfig {
            model_name: "test-model".to_owned(),
            system_prompt: "你是主笔".to_owned(),
            ..TurnConfig::default()
        }
    }

    #[allow(clippy::type_complexity)]
    fn run(
        fixture: &Fixture,
        model: &dyn ChatModel,
        config: &TurnConfig,
        responder: &mut dyn Responder,
    ) -> (Result<TurnOutput>, Vec<RunEvent>) {
        let mut events = Vec::new();
        let output = run_turn(
            &fixture.store,
            Some(&fixture.db),
            Some(1),
            model,
            1,
            1,
            config,
            &[ChatMessage::user("写一段")],
            &AtomicBool::new(false),
            responder,
            &mut |event| events.push(event),
            |_| {},
        );
        (output, events)
    }

    #[test]
    fn a_plain_reply_ends_the_turn() {
        let fixture = fixture();
        let model = Scripted::new(vec![reply("写好了。")]);
        let (output, events) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert_eq!(output.stop, Stop::Reply);
        assert_eq!(output.reply_message.message_content, "写好了。");
        assert_eq!(output.new_messages.len(), 1);
        assert!(output.tools_used.is_empty());
        assert_eq!(events.first(), Some(&RunEvent::ModelStart { round: 1 }));
        assert_eq!(events.last(), Some(&RunEvent::Finished { stop: Stop::Reply }));
        assert!(events.contains(&RunEvent::Text("写好了。".to_owned())));

        let requests = model.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].system_prompt.as_deref(), Some("你是主笔"));
        assert_eq!(requests[0].chat_messages.len(), 1);
        assert!(!requests[0].tool_specs.is_empty());
    }

    #[test]
    fn a_read_tool_runs_without_asking_and_its_result_goes_back_to_the_model() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "chapter_list", "{}")]),
            reply("共一卷一章。"),
        ]);
        let (output, events) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert_eq!(output.stop, Stop::Reply);
        assert_eq!(output.reply_message.message_content, "共一卷一章。");
        assert_eq!(output.tools_used, ["chapter_list"]);
        assert_eq!(output.new_messages.len(), 3, "工具调用、工具结果、最终回复");
        assert_eq!(output.new_messages[1].message_role, wink_core::chat::ChatRole::Tool);
        assert_eq!(output.new_messages[1].tool_call_id.as_deref(), Some("c1"));
        assert!(output.new_messages[1].message_content.contains("开端"));
        assert_eq!(
            output.total_usage,
            Usage {
                input_tokens: 10,
                output_tokens: 5,
                ..Usage::default()
            }
        );

        // 第二轮请求带着工具结果。
        let requests = model.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].chat_messages.len(), 3);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, RunEvent::ToolStart { tool_name, .. } if tool_name == "chapter_list"))
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, RunEvent::ToolEnd { ok: true, .. }))
        );
    }

    #[test]
    fn a_write_tool_asks_first_and_is_refused_when_denied() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![(
                "c1",
                "chapter_update",
                "{\"chapter_id\":2,\"chapter_content\":\"新正文\"}",
            )]),
            reply("好的，没有改。"),
        ]);
        let (output, events) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert!(output.tools_used.is_empty());
        assert!(output.new_messages[1].message_content.contains("拒绝"));
        assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "");
        let approval = events.iter().find_map(|event| match event {
            RunEvent::Approval(request) => Some(request.clone()),
            _ => None,
        });
        let approval = approval.expect("应发出审批请求");
        assert_eq!(approval.tool_name, "chapter_update");
        assert_eq!(approval.effect, tools::Effect::Write);
        assert_eq!(approval.summary, "修改章节 2 的 正文");
        assert_eq!(approval.arguments["chapter_id"], 2);
        assert!(events.iter().any(|event| matches!(event, RunEvent::ToolDenied { .. })));
    }

    #[test]
    fn an_approved_write_runs_and_the_choice_is_remembered_for_the_session() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![(
                "c1",
                "chapter_update",
                "{\"chapter_id\":2,\"chapter_content\":\"新正文\"}",
            )]),
            reply("改好了。"),
        ]);
        let (output, _) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::AllowSession),
        );
        let output = output.unwrap();
        assert_eq!(output.tools_used, ["chapter_update"]);
        assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "新正文");
        let rules = fixture.store.tool_permissions().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].permission_scope, wink_core::ai::PermissionScope::Session);
        assert_eq!(rules[0].permission_scope_id, Some(1));
    }

    #[test]
    fn a_deny_rule_skips_the_approval_entirely() {
        let fixture = fixture();
        fixture
            .store
            .set_tool_permission(&wink_core::ai::ToolPermission {
                tool_name: "chapter".to_owned(),
                tool_action: "*".to_owned(),
                permission_decision: wink_core::ai::Permission::Deny,
                permission_scope: wink_core::ai::PermissionScope::Global,
                permission_scope_id: None,
            })
            .unwrap();
        let model = Scripted::new(vec![
            tool_reply(vec![(
                "c1",
                "chapter_update",
                "{\"chapter_id\":2,\"chapter_content\":\"x\"}",
            )]),
            reply("无法修改。"),
        ]);
        let (output, events) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::AllowAlways),
        );
        let output = output.unwrap();
        assert!(output.tools_used.is_empty());
        assert!(!events.iter().any(|event| matches!(event, RunEvent::Approval(_))));
        assert_eq!(fixture.db.chapter(2).unwrap().unwrap().chapter_content, "");
    }

    #[test]
    fn tool_errors_go_back_to_the_model_instead_of_ending_the_turn() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![
                ("c1", "chapter_get", "{\"chapter_id\":999}"),
                ("c2", "chapter_get", "{oops"),
                ("c3", "no_such_tool", "{}"),
            ]),
            reply("没找到那一章。"),
        ]);
        let (output, events) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert_eq!(output.stop, Stop::Reply);
        // 找不到章节的那次调用确实执行了（虽然失败）；参数不是 JSON、工具不存在的不算。
        assert_eq!(output.tools_used, ["chapter_get"]);
        assert!(output.new_messages[1].message_content.contains("找不到"));
        assert!(output.new_messages[2].message_content.contains("JSON"));
        assert!(output.new_messages[3].message_content.contains("no_such_tool"));
        let failures = events
            .iter()
            .filter(|event| matches!(event, RunEvent::ToolEnd { ok: false, .. }))
            .count();
        assert_eq!(failures, 3);
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event, RunEvent::ToolStart { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn a_failing_tool_still_counts_as_a_tool_result() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "chapter_delete", "{\"chapter_id\":999}")]),
            reply("删不了。"),
        ]);
        let (output, _) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::AllowOnce),
        );
        assert_eq!(
            output.unwrap().new_messages[1].message_content,
            "执行失败：找不到：章节 999"
        );
    }

    #[test]
    fn the_loop_stops_after_the_configured_number_of_rounds() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "chapter_list", "{}")]),
            tool_reply(vec![("c2", "chapter_list", "{}")]),
            tool_reply(vec![("c3", "chapter_list", "{}")]),
        ]);
        let config = TurnConfig {
            max_tool_rounds: 2,
            ..config()
        };
        let (output, events) = run(
            &fixture,
            &model,
            &config,
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert_eq!(output.stop, Stop::MaxRounds);
        assert_eq!(model.requests().len(), 2);
        // 第二轮的工具调用执行了，第三轮没有。
        assert_eq!(output.tools_used, ["chapter_list", "chapter_list"]);
        assert!(events.contains(&RunEvent::Finished { stop: Stop::MaxRounds }));
    }

    #[test]
    fn cancellation_stops_before_the_next_model_call() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "chapter_list", "{}")]),
            reply("不会到这里"),
        ]);
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let output = run_turn(
            &fixture.store,
            Some(&fixture.db),
            Some(1),
            &model,
            1,
            1,
            &config(),
            &[ChatMessage::user("写一段")],
            &cancel,
            &mut permission::Fixed(ApprovalDecision::Deny),
            &mut |event| {
                if matches!(event, RunEvent::ToolEnd { .. }) {
                    cancel.store(true, Ordering::Relaxed);
                }
                events.push(event);
            },
            |_| {},
        )
        .unwrap();
        assert_eq!(output.stop, Stop::Cancelled);
        assert_eq!(model.requests().len(), 1);
    }

    #[test]
    fn a_model_error_is_reported() {
        let fixture = fixture();
        let mut model = Scripted::new(vec![reply("x")]);
        model.fail_after = 0;
        let (output, _) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        assert!(matches!(output, Err(Error::Core(wink_core::Error::Provider(_)))));
    }

    #[test]
    fn without_a_work_database_tools_cannot_run() {
        let fixture = fixture();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "chapter_list", "{}")]),
            reply("没有打开作品。"),
        ]);
        let mut events = Vec::new();
        let output = run_turn(
            &fixture.store,
            None,
            None,
            &model,
            1,
            1,
            &config(),
            &[],
            &AtomicBool::new(false),
            &mut permission::Fixed(ApprovalDecision::Deny),
            &mut |event| events.push(event),
            |_| {},
        )
        .unwrap();
        assert_eq!(output.stop, Stop::Reply);
        assert!(output.new_messages[1].message_content.contains("没有打开的作品"));
    }

    #[test]
    fn an_allowlist_narrows_the_tools_offered_to_the_model() {
        let fixture = fixture();
        let model = Scripted::new(vec![reply("好")]);
        let config = TurnConfig {
            tool_allowlist: vec!["chapter".to_owned()],
            ..config()
        };
        let (output, _) = run(
            &fixture,
            &model,
            &config,
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        output.unwrap();
        let tools = &model.requests()[0].tool_specs;
        assert!(tools.iter().all(|spec| spec.tool_name.starts_with("chapter_")));
        assert!(!tools.is_empty());
    }

    #[test]
    fn skill_tools_are_offered_when_skills_are_installed() {
        let fixture = fixture();
        fixture
            .db
            .install_skill(
                &wink_core::ai::Skill {
                    id: 0,
                    call_name: "chapter-writing".to_owned(),
                    skill_name: "章节写作".to_owned(),
                    when_to_use: "写正文时".to_owned(),
                    skill_description: String::new(),
                    skill_category: String::new(),
                    skill_body: "规则".to_owned(),
                    skill_references: vec![],
                    is_enabled: true,
                    is_builtin: true,
                    skill_version: 1,
                    is_revoked: false,
                    skill_source: String::new(),
                    created_at: 0,
                    created_by: String::new(),
                    updated_at: 0,
                    updated_by: String::new(),
                    deleted_at: None,
                    remark: String::new(),
                },
                true,
            )
            .unwrap();
        let model = Scripted::new(vec![
            tool_reply(vec![("c1", "skill_chapter-writing", "{}")]),
            reply("照规则写。"),
        ]);
        let (output, _) = run(
            &fixture,
            &model,
            &config(),
            &mut permission::Fixed(ApprovalDecision::Deny),
        );
        let output = output.unwrap();
        assert_eq!(output.tools_used, ["skill_chapter-writing"]);
        assert!(output.new_messages[1].message_content.contains("规则"));
        assert!(
            model.requests()[0]
                .tool_specs
                .iter()
                .any(|spec| spec.tool_name == "skill_chapter-writing")
        );
    }

    #[test]
    fn usage_is_recorded_for_every_model_call() {
        let fixture = fixture();
        let model = Scripted::new(vec![tool_reply(vec![("c1", "chapter_list", "{}")]), reply("完成")]);
        let mut records = Vec::new();
        let mut events = Vec::new();
        run_turn(
            &fixture.store,
            Some(&fixture.db),
            Some(9),
            &model,
            3,
            4,
            &config(),
            &[],
            &AtomicBool::new(false),
            &mut permission::Fixed(ApprovalDecision::Deny),
            &mut |event| events.push(event),
            |record| records.push(record),
        )
        .unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].provider_id, 3);
        assert_eq!(records[0].model_id, 4);
        assert_eq!(records[0].session_id, Some(9));
        assert_eq!(records[0].work_id, Some(fixture.db.work_id()));
        assert_eq!(records[0].usage_feature, Feature::Chat);
        assert_eq!(records[0].token_usage.input_tokens, 10);
    }
}
