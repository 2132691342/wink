//! wink 的领域模型与纯文本工具：叙事数据（[`model`]）、AI 数据（[`ai`]）、对话报文（[`chat`]）、
//! 中文统计与排版（[`text`]）、`SKILL.md` 解析（[`skill`]）；存储在 `wink-store`，网络在 `wink-ai`，
//! 提示词与工具循环在 `wink-agent`，界面在 `wink-app`。标识是 [`Id`]（`i64`），时间戳是 Unix 毫秒。

pub mod ai;
pub mod chat;
mod error;
pub mod model;
pub mod skill;
pub mod text;
pub mod workflow;

pub use error::{Error, Result};

/// 数据库里的标识：自增的 `INTEGER PRIMARY KEY`。
pub type Id = i64;

/// 改动是谁做的：写进 `created_by` 与 `updated_by`。wink 没有登录，所以「谁」不是账号而是
/// 改动来源：你自己、AI、导入、回滚。编辑历史与审计字段共用这一套说法，两处对得上。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Actor {
    /// 用户手动操作。
    #[default]
    User,
    /// AI 智能体写入。
    Agent,
    /// 从外部导入。
    Import,
    /// 从历史版本恢复。
    Rollback,
    /// 自动化工作流写入。
    Workflow,
}

impl Actor {
    /// 写进审计字段的名字。
    pub fn label(self) -> &'static str {
        match self {
            Actor::User => "user",
            Actor::Agent => "agent",
            Actor::Import => "import",
            Actor::Rollback => "rollback",
            Actor::Workflow => "workflow",
        }
    }

    /// 按存储的名字取值；认不出的一律当作用户，历史数据里的空串也走这里。
    pub fn from_label(text: &str) -> Actor {
        match text {
            "agent" => Actor::Agent,
            "import" => Actor::Import,
            "rollback" => Actor::Rollback,
            "workflow" => Actor::Workflow,
            _ => Actor::User,
        }
    }
}

/// 当前时间，Unix 毫秒。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 把以 `,` 分隔的标签列表拆成各项，去掉首尾空白并丢弃空项。
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 把标签列表拼成以 `, ` 分隔的文本。
pub fn join_list(items: &[String]) -> String {
    items.join(", ")
}
