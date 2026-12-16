//! 实体之间的关系。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::model::{EntityRef, Relation};

use super::WorkDb;
use crate::{Error, Result, enum_from};

impl WorkDb {
    /// 全部关系；`active_only` 为真时只含仍然生效的。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn relations(&self, active_only: bool) -> Result<Vec<Relation>> {
        let sql = if active_only {
            "SELECT * FROM relations WHERE deleted_at IS NULL AND is_active = 1 ORDER BY id"
        } else {
            "SELECT * FROM relations WHERE deleted_at IS NULL ORDER BY id"
        };
        let mut statement = self.connection.prepare(sql)?;
        let rows = statement
            .query_map([], read_relation)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 与实体 `reference` 直接相连的关系。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn relations_of(&self, reference: EntityRef) -> Result<Vec<Relation>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM relations
             WHERE deleted_at IS NULL AND ((source_kind = ?1 AND source_id = ?2) OR (target_kind = ?1 AND target_id = ?2))
             ORDER BY id",
        )?;
        let rows = statement
            .query_map(params![reference.entity_kind.key(), reference.entity_id], read_relation)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建关系并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_relation(&self, source: EntityRef, target: EntityRef, relation_name: &str) -> Result<Relation> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO relations (source_kind, source_id, target_kind, target_id, relation_name,
                                    created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?7)",
            params![
                source.entity_kind.key(),
                source.entity_id,
                target.entity_kind.key(),
                target.entity_id,
                relation_name.trim(),
                now,
                actor
            ],
        )?;
        let id = self.connection.last_insert_rowid();
        self.relation(id)?
            .ok_or_else(|| Error::Data(format!("关系 {id} 创建后读不到")))
    }

    /// 关系 `id`；已删除的关系读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn relation(&self, id: Id) -> Result<Option<Relation>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM relations WHERE id = ?1 AND deleted_at IS NULL")?;
        let relation = statement.query_row(params![id], read_relation).optional()?;
        Ok(relation)
    }

    /// 保存关系（依据、证据、生效状态、变更原因）。
    /// # Errors
    /// 数据库错误。
    pub fn update_relation(&self, relation: &Relation) -> Result<()> {
        self.connection.execute(
            "UPDATE relations SET relation_name = ?2, relation_proof = ?3, relation_evidence = ?4,
                    established_chapter_id = ?5, is_active = ?6, change_reason = ?7, updated_at = ?8,
                    updated_by = ?9, remark = ?10 WHERE id = ?1",
            params![
                relation.id,
                relation.relation_name.trim(),
                relation.relation_proof,
                relation.relation_evidence,
                relation.established_chapter_id,
                relation.is_active,
                relation.change_reason,
                wink_core::now_ms(),
                crate::actor_or_user(&relation.updated_by),
                relation.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除关系：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_relation(&self, id: Id) -> Result<()> {
        self.connection.execute(
            "UPDATE relations SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, wink_core::now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_relation(row: &rusqlite::Row<'_>) -> rusqlite::Result<Relation> {
    let audit = crate::Audit::read(row)?;
    Ok(Relation {
        id: row.get("id")?,
        source_ref: EntityRef {
            entity_kind: enum_from("source_kind", &row.get::<_, String>("source_kind")?)?,
            entity_id: row.get("source_id")?,
        },
        target_ref: EntityRef {
            entity_kind: enum_from("target_kind", &row.get::<_, String>("target_kind")?)?,
            entity_id: row.get("target_id")?,
        },
        relation_name: row.get("relation_name")?,
        relation_proof: row.get("relation_proof")?,
        relation_evidence: row.get("relation_evidence")?,
        established_chapter_id: row.get("established_chapter_id")?,
        is_active: row.get("is_active")?,
        change_reason: row.get("change_reason")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
