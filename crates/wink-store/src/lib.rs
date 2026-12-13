//! wink 的本地存储：全局库 `wink.sqlite` 与每部作品一个的 `works/<id>.sqlite`（都在应用数据目录下）。
//! 全局库存作品、集合、供应商、模型、槽位、智能体、工具权限、用量与设置；作品库存章节树、大纲、
//! 人物、实体、关系、伏笔、文档、会话、消息、规则、技能、记忆、版本、故事状态、待办与灵感。

//! 每部作品一个库：单库损坏不影响其他作品，导出与备份也以作品为单位。连接用 [`rusqlite`]，
//! 所有写操作走参数化语句；列表类的列（标签、别名）以 JSON 文本存取。

//! 入口是 [`Store`]（全局库），[`WorkDb`] 打开某部作品的库。

pub mod global;
pub mod migrate;
pub mod paths;
mod schema;
pub mod work;

pub use global::Store;
pub use paths::Paths;
pub use work::WorkDb;

use std::fmt;

/// 存储层的错误。
#[derive(Debug)]
pub enum Error {
    /// SQLite 的错误。
    Sqlite(rusqlite::Error),
    /// 读取的列无法解析（JSON、枚举名等）。
    Data(String),
    /// 文件系统错误。
    Io(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Sqlite(error) => write!(f, "数据库错误：{error}"),
            Error::Data(reason) => write!(f, "数据格式错误：{reason}"),
            Error::Io(error) => write!(f, "读写失败：{error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Sqlite(error) => Some(error),
            Error::Data(_) => None,
            Error::Io(error) => Some(error),
        }
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Error {
        Error::Sqlite(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Error {
        Error::Io(error)
    }
}

/// 存储层的 `Result`，错误类型默认是 [`Error`]。
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 打开连接时的通用设置：外键生效、WAL 日志、忙等待 5 秒、迁移用立即写锁。
pub(crate) fn open_connection(path: &std::path::Path) -> Result<rusqlite::Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut connection = rusqlite::Connection::open(path)?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;",
    )?;
    // 迁移立刻拿写锁：两个进程同时打开同一个库时，后到的那个等前一个做完，不会重复建列。
    connection.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
    Ok(connection)
}

/// 把 JSON 文本列读成 `Vec<String>`；空串与 NULL 都读成空列表。
pub(crate) fn json_list(column: &str, text: Option<String>) -> Result<Vec<String>> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return Ok(Vec::new());
    };
    serde_json::from_str(&text).map_err(|error| Error::Data(format!("列 {column} 不是字符串数组：{error}")))
}

/// 把 `Vec<String>` 写成 JSON 文本列。
pub(crate) fn json_text(items: &[String]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_owned())
}

/// 把 JSON 文本列读成 `serde_json::Value`；空串与 NULL 读成 `null`。
pub(crate) fn json_value(column: &str, text: Option<String>) -> Result<serde_json::Value> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return Ok(serde_json::Value::Null);
    };
    serde_json::from_str(&text).map_err(|error| Error::Data(format!("列 {column} 不是 JSON：{error}")))
}

/// 把存储层的错误换成 `rusqlite` 的转换错误，行读取函数可以直接用 `?`。
pub(crate) fn conv(error: Error) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
}

/// 从 JSON 文本列读出任意类型；NULL 与空串读成 `None`。
pub(crate) fn from_json<T: serde::de::DeserializeOwned>(
    column: &str,
    text: Option<String>,
) -> rusqlite::Result<Option<T>> {
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| conv(Error::Data(format!("列 {column} 不是预期的 JSON：{error}"))))
}

/// 从 JSON 文本列读出任意类型；NULL 与空串读成默认值。
pub(crate) fn from_json_or_default<T: serde::de::DeserializeOwned + Default>(
    column: &str,
    text: Option<String>,
) -> rusqlite::Result<T> {
    Ok(from_json(column, text)?.unwrap_or_default())
}

/// 把任意类型写成 JSON 文本列。
pub(crate) fn to_json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

/// 把枚举写成存储用的名字（`snake_case`）。
pub(crate) fn enum_text<T: serde::Serialize>(value: &T) -> String {
    to_json(value).trim_matches('"').to_owned()
}

/// 按存储的名字读出枚举。
pub(crate) fn enum_from<T: serde::de::DeserializeOwned>(column: &str, text: &str) -> rusqlite::Result<T> {
    serde_json::from_str(&format!("\"{text}\""))
        .map_err(|error| conv(Error::Data(format!("列 {column} 的值 {text:?} 无法识别：{error}"))))
}

/// 把路径写成文本列。
pub(crate) fn path_text(path: Option<&std::path::Path>) -> Option<String> {
    path.map(|path| path.to_string_lossy().into_owned())
}

/// 从文本列读出路径。
pub(crate) fn path_from(text: Option<String>) -> Option<std::path::PathBuf> {
    text.filter(|text| !text.is_empty()).map(Into::into)
}

/// 一行的审计字段：谁建的、谁改的、什么时候删的、备注是什么。
///
/// 各表都带这四个列（迁移 v2 补齐），所以读取时统一走这里。
pub(crate) struct Audit {
    /// 创建者。
    pub(crate) created_by: String,
    /// 最后修改者。
    pub(crate) updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub(crate) deleted_at: Option<i64>,
    /// 备注。
    pub(crate) remark: String,
}

impl Audit {
    /// 从一行里读出审计字段。
    pub(crate) fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Audit> {
        Ok(Audit {
            created_by: row.get::<_, String>("created_by")?,
            updated_by: row.get::<_, String>("updated_by")?,
            deleted_at: row.get::<_, Option<i64>>("deleted_at")?,
            remark: row.get::<_, String>("remark")?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_columns_treat_empty_as_empty() {
        assert_eq!(json_list("tags", None).unwrap(), Vec::<String>::new());
        assert_eq!(json_list("tags", Some(String::new())).unwrap(), Vec::<String>::new());
        assert_eq!(json_list("tags", Some("[\"a\",\"b\"]".to_owned())).unwrap(), ["a", "b"]);
        assert!(json_list("tags", Some("{}".to_owned())).is_err());
        assert_eq!(json_value("props", None).unwrap(), serde_json::Value::Null);
        assert!(json_value("props", Some("nope".to_owned())).is_err());
        assert_eq!(json_text(&["a".to_owned()]), "[\"a\"]");
        assert_eq!(json_text(&[]), "[]");
    }
}
