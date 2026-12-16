//! 全书大纲与时间线节拍。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::model::{Beat, Outline};

use super::WorkDb;
use crate::Result;

impl WorkDb {
    /// 全书大纲（没有记录时返回空大纲）。
    /// # Errors
    /// 数据库错误。
    pub fn outline(&self) -> Result<Outline> {
        let outline = self
            .connection
            .query_row(
                "SELECT outline_premise, outline_goal, outline_conflict, outline_stakes, outline_payoff, remark,
                        created_at, created_by, updated_at, updated_by, deleted_at
                 FROM outline WHERE id = 1",
                [],
                |row| {
                    Ok(Outline {
                        outline_premise: row.get(0)?,
                        outline_goal: row.get(1)?,
                        outline_conflict: row.get(2)?,
                        outline_stakes: row.get(3)?,
                        outline_payoff: row.get(4)?,
                        remark: row.get(5)?,
                        created_at: row.get(6)?,
                        created_by: row.get(7)?,
                        updated_at: row.get(8)?,
                        updated_by: row.get(9)?,
                        deleted_at: row.get(10)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
        Ok(outline)
    }

    /// 保存全书大纲。
    /// # Errors
    /// 数据库错误。
    pub fn save_outline(&self, outline: &Outline) -> Result<()> {
        let now = wink_core::now_ms();
        let actor = crate::actor_or_user(&outline.updated_by);
        self.connection.execute(
            "INSERT INTO outline (id, outline_premise, outline_goal, outline_conflict, outline_stakes, outline_payoff,
                    remark, created_at, created_by, updated_at, updated_by)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?7, ?8)
             ON CONFLICT (id) DO UPDATE SET outline_premise = excluded.outline_premise,
                outline_goal = excluded.outline_goal, outline_conflict = excluded.outline_conflict,
                outline_stakes = excluded.outline_stakes, outline_payoff = excluded.outline_payoff,
                remark = excluded.remark, updated_at = excluded.updated_at, updated_by = excluded.updated_by",
            params![
                outline.outline_premise,
                outline.outline_goal,
                outline.outline_conflict,
                outline.outline_stakes,
                outline.outline_payoff,
                outline.remark,
                now,
                actor
            ],
        )?;
        Ok(())
    }

    /// 全部节拍，按时间顺序。
    /// # Errors
    /// 数据库错误。
    pub fn beats(&self) -> Result<Vec<Beat>> {
        let mut statement = self.connection.prepare(
            "SELECT id, sort_order, beat_timepoint, chapter_id, beat_goal, beat_obstacle, beat_result,
                    estimated_chapters, created_at, created_by, updated_at, updated_by, deleted_at, remark
             FROM beats WHERE deleted_at IS NULL ORDER BY sort_order, id",
        )?;
        let rows = statement
            .query_map([], read_beat)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建节拍并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_beat(&self, beat_timepoint: &str, beat_goal: &str) -> Result<Beat> {
        let order: i64 =
            self.connection
                .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM beats", [], |row| {
                    row.get(0)
                })?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO beats (sort_order, beat_timepoint, beat_goal, estimated_chapters,
                    created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, 1, ?4, ?5, ?4, ?5)",
            params![order, beat_timepoint.trim(), beat_goal.trim(), now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        let mut statement = self.connection.prepare(
            "SELECT id, sort_order, beat_timepoint, chapter_id, beat_goal, beat_obstacle, beat_result,
                    estimated_chapters, created_at, created_by, updated_at, updated_by, deleted_at, remark
             FROM beats WHERE id = ?1",
        )?;
        Ok(statement.query_row(params![id], read_beat)?)
    }

    /// 保存节拍。
    /// # Errors
    /// 数据库错误。
    pub fn update_beat(&self, beat: &Beat) -> Result<()> {
        self.connection.execute(
            "UPDATE beats SET sort_order = ?2, beat_timepoint = ?3, chapter_id = ?4, beat_goal = ?5, beat_obstacle = ?6,
                    beat_result = ?7, estimated_chapters = ?8, updated_at = ?9, updated_by = ?10, remark = ?11
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                beat.id,
                beat.sort_order,
                beat.beat_timepoint.trim(),
                beat.chapter_id,
                beat.beat_goal,
                beat.beat_obstacle,
                beat.beat_result,
                beat.estimated_chapters.max(0),
                wink_core::now_ms(),
                crate::actor_or_user(&beat.updated_by),
                beat.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除节拍：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_beat(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        self.connection.execute(
            "UPDATE beats SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_beat(row: &rusqlite::Row<'_>) -> rusqlite::Result<Beat> {
    Ok(Beat {
        id: row.get(0)?,
        sort_order: row.get(1)?,
        beat_timepoint: row.get(2)?,
        chapter_id: row.get(3)?,
        beat_goal: row.get(4)?,
        beat_obstacle: row.get(5)?,
        beat_result: row.get(6)?,
        estimated_chapters: row.get(7)?,
        created_at: row.get(8)?,
        created_by: row.get(9)?,
        updated_at: row.get(10)?,
        updated_by: row.get(11)?,
        deleted_at: row.get(12)?,
        remark: row.get(13)?,
    })
}
