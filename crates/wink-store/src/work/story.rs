//! 故事进度快照。

use rusqlite::params;
use wink_core::Id;
use wink_core::model::StoryState;

use super::WorkDb;
use crate::{Result, conv, json_value, to_json};

impl WorkDb {
    /// 记一份故事进度快照并返回它的标识。
    /// # Errors
    /// 数据库错误。
    pub fn add_story_state(
        &self,
        chapter_id: Option<Id>,
        state_summary: &str,
        state_payload: &serde_json::Value,
    ) -> Result<Id> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO story_states (chapter_id, state_summary, state_payload, created_at, created_by,
                    updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?4, ?5)",
            params![chapter_id, state_summary, to_json(state_payload), now, actor],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// 最近 `limit` 份故事进度快照，最新的在前。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn story_states(&self, limit: usize) -> Result<Vec<StoryState>> {
        let mut statement = self.connection.prepare(
            "SELECT id, chapter_id, state_summary, state_payload, created_at, created_by, updated_at, updated_by,
                    deleted_at, remark
             FROM story_states WHERE deleted_at IS NULL ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rows = statement
            .query_map(params![limit.max(1) as i64], read_story_state)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

fn read_story_state(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoryState> {
    Ok(StoryState {
        id: row.get(0)?,
        chapter_id: row.get(1)?,
        state_summary: row.get(2)?,
        state_payload: json_value("state_payload", row.get(3)?).map_err(conv)?,
        created_at: row.get(4)?,
        created_by: row.get(5)?,
        updated_at: row.get(6)?,
        updated_by: row.get(7)?,
        deleted_at: row.get(8)?,
        remark: row.get(9)?,
    })
}
