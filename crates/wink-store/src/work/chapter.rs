//! 章节树：卷、章与番外。

use rusqlite::{OptionalExtension, params};
use wink_core::model::{Chapter, ChapterKind};
use wink_core::{Id, now_ms};

use super::WorkDb;
use crate::{Error, Result, enum_from, enum_text};

impl WorkDb {
    /// 全部章节节点，按父节点与排序序号；调用方用 `parent_id` 组出树。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn chapters(&self) -> Result<Vec<Chapter>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM chapters WHERE deleted_at IS NULL ORDER BY COALESCE(parent_id, 0), sort_order, id",
        )?;
        let rows = statement
            .query_map([], read_chapter)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 章节 `id`；已删除的章节读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn chapter(&self, id: Id) -> Result<Option<Chapter>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM chapters WHERE id = ?1 AND deleted_at IS NULL")?;
        let chapter = statement.query_row(params![id], read_chapter).optional()?;
        Ok(chapter)
    }

    /// 新建章节节点并返回它；`parent_id` 必须是已有的卷节点，`sort_order` 为 `None` 时排在同级最后。
    /// # Errors
    /// 数据库错误，或父节点不存在。
    pub fn create_chapter(
        &self,
        parent_id: Option<Id>,
        chapter_kind: ChapterKind,
        chapter_title: &str,
        sort_order: Option<i64>,
    ) -> Result<Chapter> {
        let order = match sort_order {
            Some(order) => order,
            None => self.connection.query_row(
                "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM chapters WHERE parent_id IS ?1",
                params![parent_id],
                |row| row.get(0),
            )?,
        };
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO chapters (parent_id, sort_order, chapter_kind, chapter_title,
                                   created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?6)",
            params![
                parent_id,
                order,
                enum_text(&chapter_kind),
                chapter_title.trim(),
                now,
                actor
            ],
        )?;
        let id = self.connection.last_insert_rowid();
        self.chapter(id)?
            .ok_or_else(|| Error::Data(format!("章节 {id} 创建后读不到")))
    }

    /// 保存章节的内容字段（标题、章纲、细纲、正文、张力、情绪、事件、进度），重算字数。
    /// # Errors
    /// 数据库错误，或章节不存在。
    pub fn update_chapter(&self, chapter: &Chapter) -> Result<()> {
        let word_count = wink_core::text::stats(&chapter.chapter_content).words() as i64;
        let updated = self.connection.execute(
            "UPDATE chapters SET chapter_title = ?2, chapter_outline = ?3, chapter_brief = ?4, chapter_content = ?5,
                    word_count = ?6, chapter_tension = ?7, chapter_emotion = ?8, chapter_events = ?9,
                    chapter_status = ?10, updated_at = ?11, updated_by = ?12, remark = ?13
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                chapter.id,
                chapter.chapter_title.trim(),
                chapter.chapter_outline,
                chapter.chapter_brief,
                chapter.chapter_content,
                word_count,
                chapter.chapter_tension.clamp(0, 10),
                chapter.chapter_emotion,
                chapter.chapter_events,
                enum_text(&chapter.chapter_status),
                now_ms(),
                crate::actor_or_user(&chapter.updated_by),
                chapter.remark,
            ],
        )?;
        if updated == 0 {
            return Err(Error::Data(format!("章节 {} 不存在", chapter.id)));
        }
        Ok(())
    }

    /// 移动章节：改父节点（卷）和同级排序。
    /// # Errors
    /// 数据库错误。
    pub fn move_chapter(&self, id: Id, parent_id: Option<Id>, sort_order: i64) -> Result<()> {
        self.connection.execute(
            "UPDATE chapters SET parent_id = ?2, sort_order = ?3, updated_at = ?4, updated_by = ?5 WHERE id = ?1",
            params![id, parent_id, sort_order, now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }

    /// 删除章节节点：软删除，子节点、正文历史随它一起隐藏。
    /// # Errors
    /// 数据库错误。
    pub fn delete_chapter(&self, id: Id) -> Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        transaction.execute(
            "UPDATE chapters SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE chapters SET deleted_at = ?2, updated_at = ?2, updated_by = ?3
             WHERE parent_id = ?1 AND deleted_at IS NULL",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// 全书字数（不含卷，也不含已删除的章节）。
    /// # Errors
    /// 数据库错误。
    pub fn total_word_count(&self) -> Result<i64> {
        let total = self.connection.query_row(
            "SELECT COALESCE(SUM(word_count), 0) FROM chapters
             WHERE chapter_kind != 'volume' AND deleted_at IS NULL",
            [],
            |row| row.get(0),
        )?;
        Ok(total)
    }
}

fn read_chapter(row: &rusqlite::Row<'_>) -> rusqlite::Result<Chapter> {
    let audit = crate::Audit::read(row)?;
    Ok(Chapter {
        id: row.get("id")?,
        parent_id: row.get("parent_id")?,
        sort_order: row.get("sort_order")?,
        chapter_kind: enum_from("chapter_kind", &row.get::<_, String>("chapter_kind")?)?,
        chapter_title: row.get("chapter_title")?,
        chapter_outline: row.get("chapter_outline")?,
        chapter_brief: row.get("chapter_brief")?,
        chapter_content: row.get("chapter_content")?,
        word_count: row.get("word_count")?,
        chapter_tension: row.get("chapter_tension")?,
        chapter_emotion: row.get("chapter_emotion")?,
        chapter_events: row.get("chapter_events")?,
        chapter_status: enum_from("chapter_status", &row.get::<_, String>("chapter_status")?)?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
