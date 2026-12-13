//! 本 crate 的错误类型。

use std::fmt;

/// wink-core 的错误。
#[derive(Debug)]
pub enum Error {
    /// 文本解析失败（技能包的 frontmatter、JSON 等），附带原因。
    Parse(String),
    /// 读写文件失败。
    Io(std::io::Error),
    /// 请求被取消。
    Cancelled,
    /// 模型网关的错误（网络、供应商、协议），附带网关的说明。
    Provider(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Parse(reason) => write!(f, "解析失败：{reason}"),
            Error::Io(error) => write!(f, "读写失败：{error}"),
            Error::Cancelled => write!(f, "已取消"),
            Error::Provider(reason) => write!(f, "模型调用失败：{reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Parse(_) | Error::Cancelled | Error::Provider(_) => None,
            Error::Io(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Error {
        Error::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Error {
        Error::Parse(error.to_string())
    }
}

/// 本 crate 的 `Result`，错误类型默认是 [`Error`]。
pub type Result<T, E = Error> = std::result::Result<T, E>;
