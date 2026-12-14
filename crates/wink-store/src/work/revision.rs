//! 章节的版本历史。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::model::{ChangeSource, Chapter, Revision};

use super::WorkDb;
use crate::{Error, Result, enum_from, enum_text};

impl WorkDb {
    /// 记一个章节版本（保存正文之前调用，或在采纳 AI 改动时调用）。
    /// # Errors
    /// 数据库错误。
    pub fn add_revision(
        &self,
        chapter_id: Id,
        revision_title: &str,
        revision_content: &str,
        change_source: ChangeSource,
    ) -> Result<Id> {
        self.connection.execute(
            "INSERT INTO revisions (chapter_id, revision_title, revision_content, change_source, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                chapter_id,
                revision_title,
                revision_content,
                enum_text(&change_source),
                wink_core::now_ms()
            ],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// 章节 `chapter_id` 的历史版本，最新的在前。章节已删除时为空。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn revisions(&self, chapter_id: Id) -> Result<Vec<Revision>> {
        let mut statement = self.connection.prepare(
            "SELECT id, chapter_id, revision_title, revision_content, change_source, created_at FROM revisions
             WHERE chapter_id = ?1 AND EXISTS (
                 SELECT 1 FROM chapters WHERE id = ?1 AND deleted_at IS NULL
             )
             ORDER BY created_at DESC, id DESC",
        )?;
        let rows = statement
            .query_map(params![chapter_id], read_revision)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 历史版本 `id`。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn revision(&self, id: Id) -> Result<Option<Revision>> {
        let mut statement = self.connection.prepare(
            "SELECT id, chapter_id, revision_title, revision_content, change_source, created_at FROM revisions WHERE id = ?1",
        )?;
        let revision = statement.query_row(params![id], read_revision).optional()?;
        Ok(revision)
    }

    /// 保留章节最近 `keep` 个版本，删除更早的。返回删除的条数。
    /// # Errors
    /// 数据库错误。
    pub fn prune_revisions(&self, chapter_id: Id, keep: usize) -> Result<usize> {
        let deleted = self.connection.execute(
            "DELETE FROM revisions WHERE chapter_id = ?1 AND id NOT IN (
                 SELECT id FROM revisions WHERE chapter_id = ?1 ORDER BY created_at DESC, id DESC LIMIT ?2
             )",
            params![chapter_id, keep.max(1) as i64],
        )?;
        Ok(deleted)
    }

    /// 把章节恢复到某个历史版本。当前内容会先留一个「回滚」快照。
    /// # Errors
    /// 章节或版本不存在，或版本不属于这个章节。
    pub fn restore_revision(&self, chapter_id: Id, revision_id: Id) -> Result<Chapter> {
        let mut chapter = self
            .chapter(chapter_id)?
            .ok_or_else(|| Error::Data(format!("章节 {chapter_id} 不存在")))?;
        let revision = self
            .revision(revision_id)?
            .ok_or_else(|| Error::Data(format!("版本 {revision_id} 不存在")))?;
        if revision.chapter_id != chapter_id {
            return Err(Error::Data(format!("版本 {revision_id} 不属于章节 {chapter_id}")));
        }
        // 先留一份当前内容：回滚本身也可以再被回滚。
        self.add_revision(
            chapter.id,
            &chapter.chapter_title,
            &chapter.chapter_content,
            ChangeSource::Rollback,
        )?;
        chapter.chapter_title = revision.revision_title.clone();
        chapter.chapter_content = revision.revision_content.clone();
        chapter.updated_by = wink_core::Actor::Rollback.label().to_owned();
        self.update_chapter(&chapter)?;
        Ok(chapter)
    }
}

fn read_revision(row: &rusqlite::Row<'_>) -> rusqlite::Result<Revision> {
    Ok(Revision {
        id: row.get(0)?,
        chapter_id: row.get(1)?,
        revision_title: row.get(2)?,
        revision_content: row.get(3)?,
        change_source: enum_from("change_source", &row.get::<_, String>(4)?)?,
        created_at: row.get(5)?,
    })
}
