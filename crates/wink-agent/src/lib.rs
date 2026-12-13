//! wink 的智能体：让模型在你的作品库里读、写、查。模块：[`prompt`] 组装系统提示；[`tools`] 模型可调用的工具与审批摘要；
//! [`permission`] 工具权限与审批；[`runner`] 工具循环；[`actions`] 快捷动作与消痕；[`memory`] 记忆提取与整理；
//! [`skills`] 技能包的导入与导出；[`builtin`] 内置的人格、提示片段与技能。本 crate 不碰界面，进度通过 [`RunEvent`] 送出。

pub mod actions;
pub mod builtin;
pub mod memory;
pub mod permission;
pub mod prompt;
pub mod runner;
pub mod skills;
pub mod tools;

pub use permission::{ApprovalDecision, ApprovalRequest, Responder};
pub use runner::{RunEvent, Stop, TurnConfig, TurnOutput, run_turn};
pub use tools::{Effect, ToolContext, ToolDef, ToolError};

use std::fmt;

/// 智能体层的错误。
#[derive(Debug)]
pub enum Error {
    /// 存储层的错误。
    Store(wink_store::Error),
    /// 领域层或模型网关的错误。
    Core(wink_core::Error),
    /// 模型返回的内容不符合约定的格式。
    Format(String),
    /// 读写文件失败。
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Store(error) => write!(f, "{error}"),
            Error::Core(error) => write!(f, "{error}"),
            Error::Format(reason) => write!(f, "模型返回的格式不对：{reason}"),
            Error::Io(error) => write!(f, "读写失败：{error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Store(error) => Some(error),
            Error::Core(error) => Some(error),
            Error::Format(_) => None,
            Error::Io(error) => Some(error),
        }
    }
}

impl From<wink_store::Error> for Error {
    fn from(error: wink_store::Error) -> Error {
        Error::Store(error)
    }
}

impl From<wink_core::Error> for Error {
    fn from(error: wink_core::Error) -> Error {
        Error::Core(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Error {
        Error::Io(error)
    }
}

/// 智能体层的 `Result`，错误类型默认是 [`Error`]。
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 估算一段文本的 token 数：中文字符按 1 个，拉丁词按 1.3 个，其余字符按 0.3 个。
///
/// 只用于判断上下文是否接近预算，不做精确计费。
pub fn estimate_tokens(text: &str) -> usize {
    let stats = wink_core::text::stats(text);
    (stats.cjk + stats.digit_runs + stats.latin_words * 13 / 10 + stats.punctuation * 3 / 10).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_estimates_track_length() {
        assert_eq!(estimate_tokens(""), 1);
        assert_eq!(estimate_tokens("你好世界"), 4);
        assert_eq!(estimate_tokens("hello world"), 2);
        let long = "字".repeat(1000);
        assert_eq!(estimate_tokens(&long), 1000);
        assert!(estimate_tokens(&"字".repeat(10_000)) > estimate_tokens(&"字".repeat(100)));
    }
}
