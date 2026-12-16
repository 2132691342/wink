//! 作品级记忆。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::ai::{Memory, MemoryKind, MemoryPriority};

use super::WorkDb;
use crate::{Result, enum_from, enum_text};

impl WorkDb {
    /// 全部记忆：核心的在前，按创建时间。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn memories(&self) -> Result<Vec<Memory>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM memories WHERE deleted_at IS NULL
             ORDER BY CASE memory_priority WHEN 'core' THEN 0 ELSE 1 END, id",
        )?;
        let work_id = self.work_id;
        let rows = statement
            .query_map([], |row| read_memory(row, work_id))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新增或合并一条记忆：内容完全相同的记忆不重复添加，返回新记忆的标识。
    /// # Errors
    /// 数据库错误。
    pub fn add_memory(
        &self,
        memory_kind: MemoryKind,
        memory_priority: MemoryPriority,
        memory_content: &str,
        source_session_id: Option<Id>,
    ) -> Result<Option<Id>> {
        let trimmed = memory_content.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        let exists: Option<Id> = self
            .connection
            .query_row(
                "SELECT id FROM memories WHERE memory_content = ?1",
                params![trimmed],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(None);
        }
        // 来源会话可能已经被删除：记不住的来源就留空，而不是让外键约束拒绝整条记忆。
        let source_session_id = match source_session_id {
            Some(id) => self
                .connection
                .query_row("SELECT id FROM sessions WHERE id = ?1", params![id], |row| {
                    row.get::<_, Id>(0)
                })
                .optional()?,
            None => None,
        };
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO memories (memory_scope, memory_kind, memory_priority, memory_content,
                                   source_session_id, created_at, created_by, updated_at, updated_by)
             VALUES ('work', ?1, ?2, ?3, ?4, ?5, ?6, ?5, ?6)",
            params![
                enum_text(&memory_kind),
                enum_text(&memory_priority),
                trimmed,
                source_session_id,
                now,
                actor
            ],
        )?;
        Ok(Some(self.connection.last_insert_rowid()))
    }

    /// 修改记忆的分类、优先级与内容。
    /// # Errors
    /// 数据库错误。
    pub fn update_memory(&self, memory: &Memory) -> Result<()> {
        self.connection.execute(
            "UPDATE memories SET memory_kind = ?2, memory_priority = ?3, memory_content = ?4, updated_at = ?5,
                    updated_by = ?6 WHERE id = ?1",
            params![
                memory.id,
                enum_text(&memory.memory_kind),
                enum_text(&memory.memory_priority),
                memory.memory_content.trim(),
                wink_core::now_ms(),
                crate::actor_or_user(&memory.updated_by)
            ],
        )?;
        Ok(())
    }

    /// 删除记忆：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_memory(&self, id: Id) -> Result<()> {
        self.connection.execute(
            "UPDATE memories SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, wink_core::now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_memory(row: &rusqlite::Row<'_>, work_id: Id) -> rusqlite::Result<Memory> {
    let audit = crate::Audit::read(row)?;
    Ok(Memory {
        id: row.get("id")?,
        memory_scope: enum_from("memory_scope", &row.get::<_, String>("memory_scope")?)?,
        work_id: Some(work_id),
        memory_kind: enum_from("memory_kind", &row.get::<_, String>("memory_kind")?)?,
        memory_priority: enum_from("memory_priority", &row.get::<_, String>("memory_priority")?)?,
        memory_content: row.get("memory_content")?,
        source_session_id: row.get("source_session_id")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
