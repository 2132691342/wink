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
                "SELECT outline_premise, outline_goal, outline_conflict, outline_stakes, outline_payoff, remark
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
        self.connection.execute(
            "INSERT INTO outline (id, outline_premise, outline_goal, outline_conflict, outline_stakes, outline_payoff, remark)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET outline_premise = excluded.outline_premise, outline_goal = excluded.outline_goal,
                outline_conflict = excluded.outline_conflict, outline_stakes = excluded.outline_stakes,
                outline_payoff = excluded.outline_payoff, remark = excluded.remark",
            params![
                outline.outline_premise,
                outline.outline_goal,
                outline.outline_conflict,
                outline.outline_stakes,
                outline.outline_payoff,
                outline.remark
            ],
        )?;
        Ok(())
    }

    /// 全部节拍，按时间顺序。
    /// # Errors
    /// 数据库错误。
    pub fn beats(&self) -> Result<Vec<Beat>> {
        let mut statement = self.connection.prepare(
            "SELECT id, sort_order, beat_timepoint, chapter_id, beat_goal, beat_obstacle, beat_result, estimated_chapters
             FROM beats ORDER BY sort_order, id",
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
        self.connection.execute(
            "INSERT INTO beats (sort_order, beat_timepoint, beat_goal, estimated_chapters) VALUES (?1, ?2, ?3, 1)",
            params![order, beat_timepoint.trim(), beat_goal.trim()],
        )?;
        let id = self.connection.last_insert_rowid();
        let mut statement = self.connection.prepare(
            "SELECT id, sort_order, beat_timepoint, chapter_id, beat_goal, beat_obstacle, beat_result, estimated_chapters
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
                    beat_result = ?7, estimated_chapters = ?8 WHERE id = ?1",
            params![
                beat.id,
                beat.sort_order,
                beat.beat_timepoint.trim(),
                beat.chapter_id,
                beat.beat_goal,
                beat.beat_obstacle,
                beat.beat_result,
                beat.estimated_chapters.max(0),
            ],
        )?;
        Ok(())
    }

    /// 删除节拍。
    /// # Errors
    /// 数据库错误。
    pub fn delete_beat(&self, id: Id) -> Result<()> {
        self.connection
            .execute("DELETE FROM beats WHERE id = ?1", params![id])?;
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
    })
}
