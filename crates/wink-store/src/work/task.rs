//! 创作待办与灵感。

use rusqlite::params;
use wink_core::Id;
use wink_core::model::{Task, TaskSource, TaskStatus, Tip};

use super::WorkDb;
use crate::{Result, enum_from, enum_text};

impl WorkDb {
    /// 全部待办：未完成的在前，按创建时间。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut statement = self.connection.prepare(
            "SELECT id, task_title, task_status, task_source, created_at, created_by, updated_at, updated_by,
                    deleted_at, remark
             FROM tasks WHERE deleted_at IS NULL
             ORDER BY CASE task_status WHEN 'todo' THEN 0 WHEN 'doing' THEN 1 ELSE 2 END, id",
        )?;
        let work_id = self.work_id;
        let rows = statement
            .query_map([], |row| read_task(row, work_id))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建待办并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_task(&self, task_title: &str, task_source: TaskSource) -> Result<Task> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO tasks (task_title, task_source, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?3, ?4)",
            params![task_title.trim(), enum_text(&task_source), now, actor],
        )?;
        Ok(Task {
            id: self.connection.last_insert_rowid(),
            work_id: Some(self.work_id),
            task_title: task_title.trim().to_owned(),
            task_status: TaskStatus::Todo,
            task_source,
            created_at: now,
            created_by: actor.to_owned(),
            updated_at: now,
            updated_by: actor.to_owned(),
            deleted_at: None,
            remark: String::new(),
        })
    }

    /// 设置待办的状态。
    /// # Errors
    /// 数据库错误。
    pub fn set_task_status(&self, id: Id, task_status: TaskStatus) -> Result<()> {
        self.connection.execute(
            "UPDATE tasks SET task_status = ?2, updated_at = ?3, updated_by = ?4 WHERE id = ?1",
            params![
                id,
                enum_text(&task_status),
                wink_core::now_ms(),
                wink_core::Actor::User.label()
            ],
        )?;
        Ok(())
    }

    /// 删除待办：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_task(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        self.connection.execute(
            "UPDATE tasks SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        Ok(())
    }

    /// 全部灵感，最新的在前。
    /// # Errors
    /// 数据库错误。
    pub fn tips(&self) -> Result<Vec<Tip>> {
        let mut statement = self.connection.prepare(
            "SELECT id, tip_content, created_at, created_by, updated_at, updated_by, deleted_at, remark
             FROM tips WHERE deleted_at IS NULL ORDER BY created_at DESC, id DESC",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok(Tip {
                    id: row.get(0)?,
                    work_id: Some(self.work_id),
                    tip_content: row.get(1)?,
                    created_at: row.get(2)?,
                    created_by: row.get(3)?,
                    updated_at: row.get(4)?,
                    updated_by: row.get(5)?,
                    deleted_at: row.get(6)?,
                    remark: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新增一条灵感并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_tip(&self, tip_content: &str) -> Result<Tip> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO tips (tip_content, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?2, ?3)",
            params![tip_content.trim(), now, actor],
        )?;
        Ok(Tip {
            id: self.connection.last_insert_rowid(),
            work_id: Some(self.work_id),
            tip_content: tip_content.trim().to_owned(),
            created_at: now,
            created_by: actor.to_owned(),
            updated_at: now,
            updated_by: actor.to_owned(),
            deleted_at: None,
            remark: String::new(),
        })
    }

    /// 删除灵感：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_tip(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        self.connection.execute(
            "UPDATE tips SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_task(row: &rusqlite::Row<'_>, work_id: Id) -> rusqlite::Result<Task> {
    Ok(Task {
        id: row.get(0)?,
        work_id: Some(work_id),
        task_title: row.get(1)?,
        task_status: enum_from("task_status", &row.get::<_, String>(2)?)?,
        task_source: enum_from("task_source", &row.get::<_, String>(3)?)?,
        created_at: row.get(4)?,
        created_by: row.get(5)?,
        updated_at: row.get(6)?,
        updated_by: row.get(7)?,
        deleted_at: row.get(8)?,
        remark: row.get(9)?,
    })
}
