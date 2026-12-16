//! 后台线程上的模型调用：把耗时的工作从界面线程挪开，结果通过通道送回界面。
//!
//! 界面线程只负责发起任务（[`start`]）和取结果（`Wink::drain_jobs`）。

mod action;
mod chat;
mod chronicle;
mod files;
mod job;
mod memory;
mod models;
mod workflow;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use wink_agent::actions::{ActionInput, ActionKind, Strength};
use wink_agent::permission::{ApprovalDecision, ApprovalRequest, Responder};
use wink_core::Id;
use wink_core::chat::ChatMessage;

use action::action;
use chat::chat;
use chronicle::chronicle;
use job::{execute, gateway, history, model_of};
use memory::{dream, extract_memory};
use models::fetch_models;
use workflow::run_workflow;

#[cfg(test)]
mod tests;

/// 结果送回界面的通道的发送端。
static SENDER: OnceLock<Mutex<Sender<JobResult>>> = OnceLock::new();

/// 唤醒界面的句柄。
static WAKER: OnceLock<Mutex<cpui::Waker>> = OnceLock::new();

/// 存储目录：后台线程自己打开库，所以要知道界面用的是哪个目录。
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// 正在进行的任务的取消标志。
static CANCELS: OnceLock<Mutex<HashMap<JobTag, Arc<AtomicBool>>>> = OnceLock::new();

/// 登记结果通道的发送端（应用启动时调用一次）。
pub fn set_sender(sender: Sender<JobResult>) {
    let _ = SENDER.set(Mutex::new(sender));
}

/// 登记唤醒器。
pub fn set_waker(waker: cpui::Waker) {
    let _ = WAKER.set(Mutex::new(waker));
}

/// 登记存储目录。
pub fn set_root(root: PathBuf) {
    let _ = ROOT.set(root);
}

fn deliver(result: JobResult) {
    if let Some(sender) = SENDER.get()
        && let Ok(sender) = sender.lock()
    {
        let _ = sender.send(result);
    }
    if let Some(waker) = WAKER.get()
        && let Ok(waker) = waker.lock()
    {
        waker.wake();
    }
}

/// 一项后台任务。
#[derive(Debug, Clone)]
pub enum Job {
    /// 一轮对话（含工具循环）。用户的消息已经存进会话，这里从会话历史接着跑。
    Chat {
        /// 作品。
        work: Id,
        /// 会话。
        session: Id,
        /// 使用的智能体（`None` 为默认的主笔）。
        agent: Option<Id>,
        /// 使用的模型。
        model: Id,
        /// 工具白名单；空表示全部。
        allowlist: Vec<String>,
    },
    /// 选中文字的快捷动作。
    Action {
        /// 作品。
        work: Id,
        /// 章节。
        chapter: Id,
        /// 动作。
        kind: ActionKind,
        /// 输入。
        input: Box<ActionInput>,
        /// 模型。
        model: Id,
        /// 消痕的强度（仅消痕）。
        strength: Strength,
    },
    /// 章节定稿后的写后事实提取。
    Chronicle {
        /// 作品。
        work: Id,
        /// 章节。
        chapter: Id,
        /// 模型。
        model: Id,
    },
    /// 从当前会话提取记忆。
    ExtractMemory {
        /// 作品。
        work: Id,
        /// 会话。
        session: Id,
        /// 模型。
        model: Id,
    },
    /// 整理全部作品的记忆。
    Dream {
        /// 模型（槽位「记忆整理」没有绑定时使用）。
        model: Id,
    },
    /// 拉取供应商的模型列表。
    FetchModels {
        /// 供应商。
        provider: Id,
    },
    /// 导入一个 TXT 文件为新作品。
    ImportTxt {
        /// 文件路径。
        path: PathBuf,
    },
    /// 从 Git 仓库导入技能包。
    ImportSkillGit {
        /// 装进哪部作品。
        work: Id,
        /// 仓库地址。
        repo: String,
        /// 仓库里的子目录。
        subdir: String,
    },
    /// 从本地目录导入技能包。
    ImportSkillDir {
        /// 装进哪部作品。
        work: Id,
        /// 目录路径。
        path: PathBuf,
    },
    /// 把作品导出到文件。
    Export {
        /// 作品。
        work: Id,
        /// 目标文件。
        path: PathBuf,
        /// 导出选项。
        options: wink_store::work::ExportOptions,
    },
    /// 运行一条自动化工作流。
    Workflow {
        /// 作品。
        work: Id,
        /// 工作流。
        workflow: Id,
        /// 使用的模型。
        model: Id,
    },
}

/// 一项后台任务的归属：用来把结果对回发起它的地方。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobTag {
    /// 会话。
    Session(Id),
    /// 章节。
    Chapter(Id),
    /// 供应商（拉取模型列表）。
    Provider(Id),
    /// 全局（记忆整理）。
    Global,
    /// 导入与导出这类本地文件工作。
    Files,
    /// 自动化工作流。
    Workflow(Id),
}

/// 后台任务的结果。
#[derive(Debug)]
pub enum JobResult {
    /// 一轮对话结束：新增的消息、用量、执行过的工具。
    Chat {
        /// 会话。
        session: Id,
        /// 新增的消息（助手消息与工具结果），按顺序。
        messages: Vec<ChatMessage>,
        /// 模型的最终回复。
        reply: String,
        /// 用量。
        usage: wink_core::chat::Usage,
        /// 执行过的工具。
        tools: Vec<String>,
    },
    /// 对话过程中的一段流式增量。
    Delta {
        /// 会话。
        session: Id,
        /// 正文增量。
        text: String,
        /// 思考增量。
        reasoning: String,
    },
    /// 对话过程中的一次工具调用：`ok` 为 `None` 表示开始执行。
    ToolStep {
        /// 会话。
        session: Id,
        /// 工具名。
        tool: String,
        /// 一句话摘要（开始执行时）。
        summary: String,
        /// 执行是否成功（结束时）。
        ok: Option<bool>,
    },
    /// 需要用户审批：带上应答通道，界面把决定发回去。
    Approval {
        /// 审批请求。
        request: ApprovalRequest,
        /// 应答通道。
        answer: Sender<ApprovalDecision>,
    },
    /// 快捷动作的结果。
    Action {
        /// 章节。
        chapter: Id,
        /// 动作。
        kind: ActionKind,
        /// 原文。
        original: String,
        /// 结果文字。
        text: String,
        /// 消痕前后的痕迹数（仅消痕）。
        traces: Option<(usize, usize)>,
    },
    /// 写后事实提取完成。
    Chronicled {
        /// 章节。
        chapter: Id,
        /// 编年史者的说明。
        summary: String,
    },
    /// 记忆提取完成。
    Memory {
        /// 新增条数。
        stored: usize,
    },
    /// 记忆整理完成。
    Dreamed {
        /// 新增条数。
        added: usize,
        /// 合并掉的条数。
        merged: usize,
        /// 修改条数。
        updated: usize,
        /// 移除条数。
        removed: usize,
    },
    /// 模型列表拉取完成。
    Models {
        /// 供应商。
        provider: Id,
        /// 模型名；拉取失败时为空。
        names: Vec<String>,
        /// 失败原因。
        error: Option<String>,
    },
    /// 任务失败或被取消。
    Failed {
        /// 任务归属。
        job: JobTag,
        /// 错误信息。
        error: String,
    },
    /// TXT 导入完成。
    Imported {
        /// 导入结果。
        summary: crate::library::ImportSummary,
    },
    /// 技能包导入完成。
    SkillImported {
        /// 技能名。
        skill_name: String,
        /// 调用名。
        call_name: String,
        /// 是否覆盖了同名的技能。
        replaced: bool,
    },
    /// 导出完成。
    Exported {
        /// 一句话说明。
        note: String,
        /// 是否是失败。
        error: bool,
    },
    /// 工作流运行过程中的进度。
    WorkflowProgress {
        /// 工作流。
        workflow: Id,
        /// 已完成的步数。
        done: usize,
        /// 总步数。
        total: usize,
        /// 当前一步在做什么。
        step_text: String,
    },
    /// 工作流运行完成。
    WorkflowDone {
        /// 工作流。
        workflow: Id,
        /// 最终状态。
        run_status: wink_core::workflow::WorkflowRunStatus,
        /// 运行摘要。
        run_summary: String,
        /// 写出的章节数。
        chapters_written: usize,
    },
}

impl Job {
    /// 任务归属。
    pub fn tag(&self) -> JobTag {
        match self {
            Job::Chat { session, .. } | Job::ExtractMemory { session, .. } => JobTag::Session(*session),
            Job::Action { chapter, .. } | Job::Chronicle { chapter, .. } => JobTag::Chapter(*chapter),
            Job::Dream { .. } => JobTag::Global,
            // 拉取模型列表在设置页上显示进度，不占用其他任务的取消标志。
            Job::FetchModels { provider } => JobTag::Provider(*provider),
            Job::ImportTxt { .. } | Job::ImportSkillGit { .. } | Job::ImportSkillDir { .. } | Job::Export { .. } => {
                JobTag::Files
            }
            Job::Workflow { workflow, .. } => JobTag::Workflow(*workflow),
        }
    }
}

/// 发起一项后台任务。
pub fn start(job: Job) {
    std::thread::spawn(move || {
        let tag = job.tag();
        let outcome = execute(&job, &register_cancel(tag));
        finish_job(tag);
        if let Err(error) = outcome {
            deliver(JobResult::Failed {
                job: tag,
                error: error.to_string(),
            });
        }
    });
}

/// 后台任务的错误：存储、智能体、模型网关与「找不到」四类。
#[derive(Debug)]
pub enum JobError {
    /// 存储层错误。
    Store(wink_store::Error),
    /// 智能体层错误。
    Agent(wink_agent::Error),
    /// 模型网关错误。
    Provider(wink_ai::Error),
    /// 请求被取消。
    Cancelled,
    /// 找不到需要的东西。
    NotFound(String),
}

impl std::fmt::Display for JobError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JobError::Store(error) => write!(f, "{error}"),
            JobError::Agent(error) => write!(f, "{error}"),
            JobError::Provider(error) => write!(f, "{error}"),
            JobError::Cancelled => write!(f, "已取消"),
            JobError::NotFound(what) => write!(f, "找不到：{what}"),
        }
    }
}

impl std::error::Error for JobError {}

impl From<wink_store::Error> for JobError {
    fn from(error: wink_store::Error) -> JobError {
        JobError::Store(error)
    }
}

impl From<wink_agent::Error> for JobError {
    fn from(error: wink_agent::Error) -> JobError {
        match error {
            wink_agent::Error::Core(wink_core::Error::Cancelled) => JobError::Cancelled,
            other => JobError::Agent(other),
        }
    }
}

impl From<wink_ai::Error> for JobError {
    fn from(error: wink_ai::Error) -> JobError {
        match error {
            wink_ai::Error::Cancelled => JobError::Cancelled,
            other => JobError::Provider(other),
        }
    }
}

/// 后台任务的 `Result`，错误类型默认是 [`JobError`]。
pub type JobResultOf<T, E = JobError> = std::result::Result<T, E>;

/// 某项任务的取消标志；重复登记时返回已有的标志。
fn register_cancel(tag: JobTag) -> Arc<AtomicBool> {
    let map = CANCELS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut map = map.lock().expect("取消标志表可用");
    map.entry(tag)
        .or_insert_with(|| Arc::new(AtomicBool::new(false)))
        .clone()
}

/// 取消某项任务。
pub fn cancel_job(tag: JobTag) {
    if let Some(map) = CANCELS.get()
        && let Ok(map) = map.lock()
        && let Some(flag) = map.get(&tag)
    {
        flag.store(true, Ordering::Relaxed);
    }
}

/// 某项任务是否正在运行（已登记且尚未取消）。
pub fn is_running(tag: JobTag) -> bool {
    CANCELS
        .get()
        .and_then(|map| map.lock().ok())
        .and_then(|map| map.get(&tag).cloned())
        .is_some_and(|flag| !flag.load(Ordering::Relaxed))
}

/// 任务结束时清除它的取消标志。
pub fn finish_job(tag: JobTag) {
    if let Some(map) = CANCELS.get()
        && let Ok(mut map) = map.lock()
    {
        map.remove(&tag);
    }
}
/// 通过通道向界面询问审批。
struct ChannelResponder;

impl Responder for ChannelResponder {
    fn ask(&mut self, request: &ApprovalRequest) -> ApprovalDecision {
        let (sender, receiver): (Sender<ApprovalDecision>, Receiver<ApprovalDecision>) = std::sync::mpsc::channel();
        deliver(JobResult::Approval {
            request: request.clone(),
            answer: sender,
        });
        // 界面关闭且通道断开时，按拒绝处理。
        receiver.recv().unwrap_or(ApprovalDecision::Deny)
    }
}
