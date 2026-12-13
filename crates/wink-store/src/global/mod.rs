//! 全局库：作品、集合、供应商、模型、槽位、智能体、工具权限、用量、设置。[`Store`] 持有一个连接
//! 和存储目录；作品内容在各自的 [`WorkDb`](crate::WorkDb) 里，用 [`Store::open_work`] 打开。

mod agent;
mod permission;
mod provider;
mod setting;
#[cfg(test)]
mod tests;
mod usage;
mod work;

pub use usage::UsageSummary;

use std::path::PathBuf;

use rusqlite::Connection;
use wink_core::Id;

use crate::paths::Paths;
use crate::work::WorkDb;
use crate::{Error, Result, migrate};

/// 全局库。
pub struct Store {
    connection: Connection,
    paths: Paths,
}

impl Store {
    /// 打开（或创建）`paths` 下的全局库，并迁移到最新结构。
    /// # Errors
    /// 目录、数据库无法创建，或迁移失败。
    pub fn open(paths: Paths) -> Result<Store> {
        paths.ensure()?;
        let connection = paths.open_global()?;
        migrate::migrate_global(&connection)?;
        Ok(Store { connection, paths })
    }

    /// 在内存中打开一个全局库：作品库仍然落在 `paths` 下（内存连接无法给别的进程或连接找到）。
    /// # Errors
    /// 迁移失败。
    pub fn in_memory(paths: Paths) -> Result<Store> {
        let mut connection = Connection::open_in_memory()?;
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        connection.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
        migrate::migrate_global(&connection)?;
        paths.ensure()?;
        Ok(Store { connection, paths })
    }

    /// 存储目录。
    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    /// 底层连接（备份、完整性检查等）。
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// 打开作品 `work_id` 的库（不存在时创建并迁移）。
    /// # Errors
    /// 作品不存在，或数据库无法创建、迁移失败。
    pub fn open_work(&self, work_id: Id) -> Result<WorkDb> {
        if self.work(work_id)?.is_none() {
            return Err(Error::Data(format!("作品 {work_id} 不存在")));
        }
        let path: PathBuf = self.paths.work_db(work_id);
        let connection = self.paths.open_work(work_id)?;
        migrate::migrate_work(&connection)?;
        WorkDb::from_connection(connection, work_id, path)
    }
}
