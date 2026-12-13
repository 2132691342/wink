//! 作品库：章节树、大纲与节拍、人物、实体、关系、伏笔、设定文档、版本历史、故事状态、会话与消息、
//! 规则、技能、记忆、待办、灵感。[`WorkDb`] 持有一个作品的库连接；作品之间的数据互不可见。

mod chapter;
mod character;
mod document;
mod entity;
mod export;
mod foreshadow;
mod memory;
mod outline;
mod relation;
mod revision;
mod rule;
mod session;
mod skill;
mod story;
mod task;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use wink_core::Id;

use crate::Result;

pub use export::{ExportFormat, ExportOptions, ExportResult};

/// 一部作品的库。
pub struct WorkDb {
    connection: Connection,
    work_id: Id,
    path: PathBuf,
}

impl WorkDb {
    /// 以已有的连接构造（由 [`Store::open_work`](crate::Store::open_work) 调用）。
    /// # Errors
    /// 外键约束无法启用。
    pub fn from_connection(connection: Connection, work_id: Id, path: PathBuf) -> Result<WorkDb> {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(WorkDb {
            connection,
            work_id,
            path,
        })
    }

    /// 作品标识。
    pub fn work_id(&self) -> Id {
        self.work_id
    }

    /// 库文件的路径。
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 底层连接（备份、完整性检查等）。
    pub fn connection(&self) -> &Connection {
        &self.connection
    }
}
