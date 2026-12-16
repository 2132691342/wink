//! 伏笔：铺垫在哪里、兑现在哪里。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::model::Foreshadowing;

use super::WorkDb;
use crate::{Error, Result, enum_from, enum_text};

impl WorkDb {
    /// 全部伏笔，按状态（待埋 → 已埋 → 已兑 → 废弃）与创建时间。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn foreshadowings(&self) -> Result<Vec<Foreshadowing>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM foreshadowings WHERE deleted_at IS NULL
             ORDER BY CASE foreshadow_status WHEN 'pending' THEN 0 WHEN 'planted' THEN 1 WHEN 'paid' THEN 2 ELSE 3 END, id",
        )?;
        let rows = statement
            .query_map([], read_foreshadowing)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 伏笔 `id`；已删除的伏笔读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn foreshadowing(&self, id: Id) -> Result<Option<Foreshadowing>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM foreshadowings WHERE id = ?1 AND deleted_at IS NULL")?;
        let foreshadowing = statement.query_row(params![id], read_foreshadowing).optional()?;
        Ok(foreshadowing)
    }

    /// 新建伏笔并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_foreshadowing(&self, foreshadow_title: &str, foreshadow_setup: &str) -> Result<Foreshadowing> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO foreshadowings (foreshadow_title, foreshadow_setup,
                                        created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?3, ?4)",
            params![foreshadow_title.trim(), foreshadow_setup, now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.foreshadowing(id)?
            .ok_or_else(|| Error::Data(format!("伏笔 {id} 创建后读不到")))
    }

    /// 保存伏笔。
    /// # Errors
    /// 数据库错误，或伏笔不存在。
    pub fn update_foreshadowing(&self, foreshadowing: &Foreshadowing) -> Result<()> {
        let updated = self.connection.execute(
            "UPDATE foreshadowings SET foreshadow_title = ?2, foreshadow_setup = ?3, foreshadow_payoff = ?4,
                    setup_chapter_id = ?5, payoff_chapter_id = ?6, foreshadow_status = ?7, remark = ?8, updated_at = ?9,
                    updated_by = ?10
             WHERE id = ?1",
            params![
                foreshadowing.id,
                foreshadowing.foreshadow_title.trim(),
                foreshadowing.foreshadow_setup,
                foreshadowing.foreshadow_payoff,
                foreshadowing.setup_chapter_id,
                foreshadowing.payoff_chapter_id,
                enum_text(&foreshadowing.foreshadow_status),
                foreshadowing.remark,
                wink_core::now_ms(),
                crate::actor_or_user(&foreshadowing.updated_by),
            ],
        )?;
        if updated == 0 {
            return Err(Error::Data(format!("伏笔 {} 不存在", foreshadowing.id)));
        }
        Ok(())
    }

    /// 删除伏笔：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_foreshadowing(&self, id: Id) -> Result<()> {
        self.connection.execute(
            "UPDATE foreshadowings SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, wink_core::now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_foreshadowing(row: &rusqlite::Row<'_>) -> rusqlite::Result<Foreshadowing> {
    let audit = crate::Audit::read(row)?;
    Ok(Foreshadowing {
        id: row.get("id")?,
        foreshadow_title: row.get("foreshadow_title")?,
        foreshadow_setup: row.get("foreshadow_setup")?,
        foreshadow_payoff: row.get("foreshadow_payoff")?,
        setup_chapter_id: row.get("setup_chapter_id")?,
        payoff_chapter_id: row.get("payoff_chapter_id")?,
        foreshadow_status: enum_from("foreshadow_status", &row.get::<_, String>("foreshadow_status")?)?,
        remark: row.get("remark")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
    })
}
