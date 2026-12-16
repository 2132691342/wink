//! 通用实体：物品、势力、生物、技能、地点。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::model::{Entity, EntityKind, EntityRef};

use super::WorkDb;
use crate::{Error, Result, conv, enum_from, json_list, json_text, json_value, to_json};

impl WorkDb {
    /// 全部实体，按种类和名称。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn entities(&self) -> Result<Vec<Entity>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM entities WHERE deleted_at IS NULL ORDER BY entity_kind, entity_name, id")?;
        let rows = statement
            .query_map([], read_entity)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 某种类的实体。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn entities_of(&self, entity_kind: EntityKind) -> Result<Vec<Entity>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM entities WHERE entity_kind = ?1 AND deleted_at IS NULL ORDER BY entity_name, id")?;
        let rows = statement
            .query_map(params![entity_kind.key()], read_entity)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 实体 `id`；已删除的实体读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn entity(&self, id: Id) -> Result<Option<Entity>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM entities WHERE id = ?1 AND deleted_at IS NULL")?;
        let entity = statement.query_row(params![id], read_entity).optional()?;
        Ok(entity)
    }

    /// 新建实体并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_entity(&self, entity_kind: EntityKind, entity_name: &str) -> Result<Entity> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO entities (entity_kind, entity_name, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?3, ?4)",
            params![entity_kind.key(), entity_name.trim(), now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.entity(id)?
            .ok_or_else(|| Error::Data(format!("实体 {id} 创建后读不到")))
    }

    /// 保存实体。
    /// # Errors
    /// 数据库错误，或实体不存在。
    pub fn update_entity(&self, entity: &Entity) -> Result<()> {
        let updated = self.connection.execute(
            "UPDATE entities SET entity_kind = ?2, entity_name = ?3, entity_summary = ?4, entity_detail = ?5,
                    entity_tags = ?6, parent_id = ?7, entity_properties = ?8, updated_at = ?9,
                    updated_by = ?10, remark = ?11 WHERE id = ?1",
            params![
                entity.id,
                entity.entity_kind.key(),
                entity.entity_name.trim(),
                entity.entity_summary,
                entity.entity_detail,
                json_text(&entity.entity_tags),
                entity.parent_id,
                to_json(&entity.entity_properties),
                wink_core::now_ms(),
                crate::actor_or_user(&entity.updated_by),
                entity.remark,
            ],
        )?;
        if updated == 0 {
            return Err(Error::Data(format!("实体 {} 不存在", entity.id)));
        }
        Ok(())
    }

    /// 删除实体：软删除，指向它的关系一并软删除，子实体的父引用清空。
    /// # Errors
    /// 数据库错误。
    pub fn delete_entity(&self, id: Id) -> Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        let entity_kind: Option<String> = transaction
            .query_row("SELECT entity_kind FROM entities WHERE id = ?1", params![id], |row| {
                row.get(0)
            })
            .optional()?;
        if let Some(entity_kind) = entity_kind {
            transaction.execute(
                "UPDATE relations SET deleted_at = ?3, updated_at = ?3, updated_by = ?4
                 WHERE deleted_at IS NULL AND ((source_kind = ?2 AND source_id = ?1) OR (target_kind = ?2 AND target_id = ?1))",
                params![id, entity_kind, now, actor],
            )?;
            transaction.execute(
                "UPDATE entities SET parent_id = NULL, updated_at = ?2, updated_by = ?3 WHERE parent_id = ?1",
                params![id, now, actor],
            )?;
        }
        transaction.execute(
            "UPDATE entities SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// 实体 `reference` 的显示名（人物从人物表取，其余从实体表取）。
    /// # Errors
    /// 数据库错误。
    pub fn entity_name(&self, reference: EntityRef) -> Result<Option<String>> {
        let display_name = match reference.entity_kind {
            EntityKind::Character => self
                .connection
                .query_row(
                    "SELECT character_name FROM characters WHERE id = ?1",
                    params![reference.entity_id],
                    |row| row.get(0),
                )
                .optional()?,
            _ => self
                .connection
                .query_row(
                    "SELECT entity_name FROM entities WHERE id = ?1",
                    params![reference.entity_id],
                    |row| row.get(0),
                )
                .optional()?,
        };
        Ok(display_name)
    }
}

fn read_entity(row: &rusqlite::Row<'_>) -> rusqlite::Result<Entity> {
    let audit = crate::Audit::read(row)?;
    Ok(Entity {
        id: row.get("id")?,
        entity_kind: enum_from("entity_kind", &row.get::<_, String>("entity_kind")?)?,
        entity_name: row.get("entity_name")?,
        entity_summary: row.get("entity_summary")?,
        entity_detail: row.get("entity_detail")?,
        entity_tags: json_list("entity_tags", row.get("entity_tags")?).map_err(conv)?,
        parent_id: row.get("parent_id")?,
        entity_properties: json_value("entity_properties", row.get("entity_properties")?).map_err(conv)?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
