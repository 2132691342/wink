//! 供应商、模型与用途槽位。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::ai::{Model, ModelCaps, Protocol, Provider, Slot, SlotBinding};

use super::Store;
use crate::{Error, Result, enum_from, enum_text};

impl Store {
    /// 全部供应商，按排序序号。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn providers(&self) -> Result<Vec<Provider>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM providers WHERE deleted_at IS NULL ORDER BY sort_order, id")?;
        let rows = statement
            .query_map([], read_provider)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 供应商 `id`；已删除的供应商读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn provider(&self, id: Id) -> Result<Option<Provider>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM providers WHERE id = ?1 AND deleted_at IS NULL")?;
        let provider = statement.query_row(params![id], read_provider).optional()?;
        Ok(provider)
    }

    /// 新建供应商并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_provider(
        &self,
        provider_name: &str,
        provider_protocol: Protocol,
        provider_base_url: &str,
        provider_api_key: &str,
    ) -> Result<Provider> {
        let next: i64 =
            self.connection
                .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM providers", [], |row| {
                    row.get(0)
                })?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO providers (provider_name, provider_protocol, provider_base_url, provider_api_key, sort_order,
                    created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?7)",
            params![
                provider_name.trim(),
                enum_text(&provider_protocol),
                provider_base_url.trim(),
                provider_api_key.trim(),
                next,
                now,
                actor,
            ],
        )?;
        let id = self.connection.last_insert_rowid();
        self.provider(id)?
            .ok_or_else(|| Error::Data(format!("供应商 {id} 创建后读不到")))
    }

    /// 保存供应商的设置。
    /// # Errors
    /// 数据库错误。
    pub fn update_provider(&self, provider: &Provider) -> Result<()> {
        self.connection.execute(
            "UPDATE providers SET provider_name = ?2, provider_protocol = ?3, provider_base_url = ?4,
                    provider_api_key = ?5, is_enabled = ?6, sort_order = ?7, updated_at = ?8,
                    updated_by = ?9, remark = ?10
             WHERE id = ?1",
            params![
                provider.id,
                provider.provider_name.trim(),
                enum_text(&provider.provider_protocol),
                provider.provider_base_url.trim(),
                provider.provider_api_key.trim(),
                provider.is_enabled,
                provider.sort_order,
                wink_core::now_ms(),
                crate::actor_or_user(&provider.updated_by),
                provider.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除供应商：软删除，它的模型一并软删除，槽位绑定清空。
    /// # Errors
    /// 数据库错误。
    pub fn delete_provider(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "UPDATE models SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE provider_id = ?1",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE slots SET model_id = NULL WHERE model_id IN (SELECT id FROM models WHERE provider_id = ?1)",
            params![id],
        )?;
        transaction.execute(
            "UPDATE providers SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// 全部模型，按供应商和名字。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn models(&self) -> Result<Vec<Model>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM models WHERE deleted_at IS NULL ORDER BY provider_id, model_name")?;
        let rows = statement
            .query_map([], read_model)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 供应商 `provider_id` 的模型。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn models_of(&self, provider_id: Id) -> Result<Vec<Model>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM models WHERE provider_id = ?1 AND deleted_at IS NULL ORDER BY model_name")?;
        let rows = statement
            .query_map(params![provider_id], read_model)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 模型 `id`；已删除的模型读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn model(&self, id: Id) -> Result<Option<Model>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM models WHERE id = ?1 AND deleted_at IS NULL")?;
        let model = statement.query_row(params![id], read_model).optional()?;
        Ok(model)
    }

    /// 登记一个模型；同名模型已存在时更新它的能力和显示名。
    /// # Errors
    /// 数据库错误。
    pub fn upsert_model(
        &self,
        provider_id: Id,
        model_name: &str,
        model_label: &str,
        model_caps: ModelCaps,
    ) -> Result<Model> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO models (provider_id, model_name, model_label, supports_tools, supports_streaming, supports_vision,
                    supports_reasoning, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?8, ?9)
             ON CONFLICT (provider_id, model_name) DO UPDATE SET
                model_label = excluded.model_label, supports_tools = excluded.supports_tools,
                supports_streaming = excluded.supports_streaming, supports_vision = excluded.supports_vision,
                supports_reasoning = excluded.supports_reasoning, updated_at = excluded.updated_at,
                updated_by = excluded.updated_by",
            params![
                provider_id,
                model_name.trim(),
                model_label.trim(),
                model_caps.supports_tools,
                model_caps.supports_streaming,
                model_caps.supports_vision,
                model_caps.supports_reasoning,
                now,
                actor,
            ],
        )?;
        let id: Id = self.connection.query_row(
            "SELECT id FROM models WHERE provider_id = ?1 AND model_name = ?2",
            params![provider_id, model_name.trim()],
            |row| row.get(0),
        )?;
        self.model(id)?
            .ok_or_else(|| Error::Data(format!("模型 {id} 写入后读不到")))
    }

    /// 删除模型：软删除，槽位绑定清空。
    /// # Errors
    /// 数据库错误。
    pub fn delete_model(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute("UPDATE slots SET model_id = NULL WHERE model_id = ?1", params![id])?;
        transaction.execute(
            "UPDATE models SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// 全部槽位的配置；没有记录的槽位按「跟随主对话、启用」返回。
    /// # Errors
    /// 数据库错误。
    pub fn slots(&self) -> Result<Vec<SlotBinding>> {
        let mut statement = self
            .connection
            .prepare("SELECT slot_kind, model_id, is_enabled FROM slots")?;
        let stored = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<Id>>(1)?,
                    row.get::<_, bool>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Slot::ALL
            .into_iter()
            .map(|slot| {
                let found = stored.iter().find(|(slot_key, _, _)| slot_key == slot.key());
                SlotBinding {
                    slot_kind: slot,
                    model_id: found.and_then(|(_, model_id, _)| *model_id),
                    is_enabled: found.is_none_or(|(_, _, is_enabled)| *is_enabled),
                }
            })
            .collect())
    }

    /// 设置一个槽位的模型与启用状态。
    /// # Errors
    /// 数据库错误。
    pub fn set_slot(&self, slot: Slot, model_id: Option<Id>, is_enabled: bool) -> Result<()> {
        self.connection.execute(
            "INSERT INTO slots (slot_kind, model_id, is_enabled) VALUES (?1, ?2, ?3)
             ON CONFLICT (slot_kind) DO UPDATE SET model_id = excluded.model_id, is_enabled = excluded.is_enabled",
            params![slot.key(), model_id, is_enabled],
        )?;
        Ok(())
    }

    /// 槽位实际使用的模型：槽位绑定的模型，否则是主对话的模型。
    /// # Errors
    /// 数据库错误。
    pub fn resolve_slot(&self, slot: Slot) -> Result<Option<Model>> {
        let binding = self.slots()?.into_iter().find(|binding| binding.slot_kind == slot);
        let model_id = match binding {
            Some(binding) if binding.is_enabled => binding.model_id,
            Some(_) => None,
            None => None,
        };
        let model_id = match model_id {
            Some(id) => Some(id),
            None if slot != Slot::Chat => self
                .slots()?
                .into_iter()
                .find(|binding| binding.slot_kind == Slot::Chat)
                .and_then(|binding| binding.model_id),
            None => None,
        };
        match model_id {
            Some(id) => self.model(id),
            None => Ok(None),
        }
    }
}

fn read_provider(row: &rusqlite::Row<'_>) -> rusqlite::Result<Provider> {
    let audit = crate::Audit::read(row)?;
    Ok(Provider {
        id: row.get("id")?,
        provider_name: row.get("provider_name")?,
        provider_protocol: enum_from("provider_protocol", &row.get::<_, String>("provider_protocol")?)?,
        provider_base_url: row.get("provider_base_url")?,
        provider_api_key: row.get("provider_api_key")?,
        is_enabled: row.get("is_enabled")?,
        sort_order: row.get("sort_order")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}

fn read_model(row: &rusqlite::Row<'_>) -> rusqlite::Result<Model> {
    let audit = crate::Audit::read(row)?;
    Ok(Model {
        id: row.get("id")?,
        provider_id: row.get("provider_id")?,
        model_name: row.get("model_name")?,
        model_label: row.get("model_label")?,
        model_caps: ModelCaps {
            supports_tools: row.get("supports_tools")?,
            supports_streaming: row.get("supports_streaming")?,
            supports_vision: row.get("supports_vision")?,
            supports_reasoning: row.get("supports_reasoning")?,
        },
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
