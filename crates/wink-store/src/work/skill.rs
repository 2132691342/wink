//! 技能包：正文、附件与变更历史。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::ai::{Skill, SkillReference, SkillRevision, SkillRevisionKind};

use super::WorkDb;
use crate::{Error, Result, enum_from, enum_text, from_json_or_default, to_json};

impl WorkDb {
    /// 全部技能，按显示名。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn skills(&self) -> Result<Vec<Skill>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM skills WHERE deleted_at IS NULL ORDER BY skill_name, id")?;
        let mut rows = statement
            .query_map([], read_skill)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let references = self.all_references()?;
        for skill in &mut rows {
            skill.skill_references = references
                .iter()
                .filter(|reference| reference.skill_id == skill.id)
                .cloned()
                .collect();
        }
        Ok(rows)
    }

    /// 技能 `id`；已删除的技能读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn skill(&self, id: Id) -> Result<Option<Skill>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM skills WHERE id = ?1 AND deleted_at IS NULL")?;
        let mut skill = statement.query_row(params![id], read_skill).optional()?;
        if let Some(skill) = &mut skill {
            skill.skill_references = self.references(skill.id)?;
        }
        Ok(skill)
    }

    /// 按调用名取技能。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn skill_by_call_name(&self, call_name: &str) -> Result<Option<Skill>> {
        let id: Option<Id> = self
            .connection
            .query_row(
                "SELECT id FROM skills WHERE call_name = ?1",
                params![call_name],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(id) => self.skill(id),
            None => Ok(None),
        }
    }

    /// 安装或更新技能；返回（技能，调用名是否已存在）。调用名已存在时允许覆盖才更新并记一条「升级」历史。
    /// # Errors
    /// 调用名冲突且不允许覆盖，或数据库错误。
    pub fn install_skill(&self, skill: &Skill, overwrite: bool) -> Result<(Skill, bool)> {
        let existing: Option<Id> = self
            .connection
            .query_row(
                "SELECT id FROM skills WHERE call_name = ?1",
                params![skill.call_name],
                |row| row.get(0),
            )
            .optional()?;
        if existing.is_some() && !overwrite {
            return Err(Error::Data(format!("调用名 {} 已被占用", skill.call_name)));
        }
        let now = wink_core::now_ms();
        let revision_kind = if existing.is_some() {
            SkillRevisionKind::Upgrade
        } else {
            SkillRevisionKind::Install
        };
        let id = match existing {
            Some(id) => {
                self.connection.execute(
                    "UPDATE skills SET skill_name = ?2, when_to_use = ?3, skill_description = ?4, skill_category = ?5,
                            skill_body = ?6, is_enabled = ?7, is_builtin = ?8, skill_version = skill_version + 1,
                            is_revoked = ?9, skill_source = ?10, updated_at = ?11, updated_by = ?12, remark = ?13
                     WHERE id = ?1",
                    params![
                        id,
                        skill.skill_name,
                        skill.when_to_use,
                        skill.skill_description,
                        skill.skill_category,
                        skill.skill_body,
                        skill.is_enabled,
                        skill.is_builtin,
                        skill.is_revoked,
                        skill.skill_source,
                        now,
                        crate::actor_or_user(&skill.updated_by),
                        skill.remark,
                    ],
                )?;
                self.connection
                    .execute("DELETE FROM skill_references WHERE skill_id = ?1", params![id])?;
                id
            }
            None => {
                let actor = crate::actor_or_user(&skill.created_by);
                self.connection.execute(
                    "INSERT INTO skills (call_name, skill_name, when_to_use, skill_description, skill_category, skill_body,
                            is_enabled, is_builtin, skill_version, is_revoked, skill_source, created_at, created_by,
                            updated_at, updated_by)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?12, ?13)",
                    params![
                        skill.call_name,
                        skill.skill_name,
                        skill.when_to_use,
                        skill.skill_description,
                        skill.skill_category,
                        skill.skill_body,
                        skill.is_enabled,
                        skill.is_builtin,
                        skill.skill_version.max(1),
                        skill.is_revoked,
                        skill.skill_source,
                        now,
                        actor,
                    ],
                )?;
                self.connection.last_insert_rowid()
            }
        };
        for reference in &skill.skill_references {
            self.connection.execute(
                "INSERT INTO skill_references (skill_id, reference_path, reference_kind, reference_content, reference_size)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    reference.reference_path,
                    enum_text(&reference.reference_kind),
                    reference.reference_content,
                    reference.reference_content.len() as i64,
                ],
            )?;
        }
        self.add_skill_revision(id, revision_kind, &skill.skill_body, &skill.skill_references)?;
        let installed = self
            .skill(id)?
            .ok_or_else(|| Error::Data(format!("技能 {id} 写入后读不到")))?;
        Ok((installed, existing.is_some()))
    }

    /// 技能 `skill_id` 的附件。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn references(&self, skill_id: Id) -> Result<Vec<SkillReference>> {
        let mut statement = self.connection.prepare(
            "SELECT id, skill_id, reference_path, reference_kind, reference_content, reference_size
             FROM skill_references WHERE skill_id = ?1 ORDER BY reference_path",
        )?;
        let rows = statement
            .query_map(params![skill_id], read_reference)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 技能 `skill_id` 路径为 `reference_path` 的附件。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn reference(&self, skill_id: Id, reference_path: &str) -> Result<Option<SkillReference>> {
        let mut statement = self.connection.prepare(
            "SELECT id, skill_id, reference_path, reference_kind, reference_content, reference_size
             FROM skill_references WHERE skill_id = ?1 AND reference_path = ?2",
        )?;
        let reference = statement
            .query_row(params![skill_id, reference_path], read_reference)
            .optional()?;
        Ok(reference)
    }

    /// 记一条技能变更历史。
    /// # Errors
    /// 数据库错误。
    pub fn add_skill_revision(
        &self,
        skill_id: Id,
        revision_kind: SkillRevisionKind,
        revision_body: &str,
        references: &[SkillReference],
    ) -> Result<Id> {
        let revision_files: Vec<(&str, &str)> = references
            .iter()
            .map(|reference| (reference.reference_path.as_str(), reference.reference_content.as_str()))
            .collect();
        self.connection.execute(
            "INSERT INTO skill_revisions (skill_id, revision_kind, revision_body, revision_files, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                skill_id,
                enum_text(&revision_kind),
                revision_body,
                to_json(&revision_files),
                wink_core::now_ms()
            ],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    /// 技能 `skill_id` 的变更历史，最新的在前。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn skill_revisions(&self, skill_id: Id) -> Result<Vec<SkillRevision>> {
        let mut statement = self.connection.prepare(
            "SELECT id, skill_id, revision_kind, revision_body, revision_files, created_at FROM skill_revisions
             WHERE skill_id = ?1 ORDER BY id DESC",
        )?;
        let rows = statement
            .query_map(params![skill_id], read_skill_revision)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 设置技能的启用与撤销状态。
    /// # Errors
    /// 数据库错误。
    pub fn set_skill_state(&self, id: Id, is_enabled: bool, is_revoked: bool) -> Result<()> {
        self.connection.execute(
            "UPDATE skills SET is_enabled = ?2, is_revoked = ?3, updated_at = ?4, updated_by = ?5 WHERE id = ?1",
            params![
                id,
                is_enabled,
                is_revoked,
                wink_core::now_ms(),
                wink_core::Actor::User.label()
            ],
        )?;
        Ok(())
    }

    /// 删除技能：软删除（附件与历史保留，便于追溯）。内置技能不能删除。
    /// # Errors
    /// 数据库错误，或尝试删除内置技能。
    pub fn delete_skill(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        let deleted = self.connection.execute(
            "UPDATE skills SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1 AND is_builtin = 0",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        if deleted == 0 {
            return Err(Error::Data("内置技能不能删除，可以禁用".to_owned()));
        }
        Ok(())
    }

    fn all_references(&self) -> Result<Vec<SkillReference>> {
        let mut statement = self.connection.prepare(
            "SELECT id, skill_id, reference_path, reference_kind, reference_content, reference_size
             FROM skill_references ORDER BY skill_id, reference_path",
        )?;
        let rows = statement
            .query_map([], read_reference)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

fn read_skill(row: &rusqlite::Row<'_>) -> rusqlite::Result<Skill> {
    let audit = crate::Audit::read(row)?;
    Ok(Skill {
        id: row.get("id")?,
        call_name: row.get("call_name")?,
        skill_name: row.get("skill_name")?,
        when_to_use: row.get("when_to_use")?,
        skill_description: row.get("skill_description")?,
        skill_category: row.get("skill_category")?,
        skill_body: row.get("skill_body")?,
        skill_references: Vec::new(),
        is_enabled: row.get("is_enabled")?,
        is_builtin: row.get("is_builtin")?,
        skill_version: row.get("skill_version")?,
        is_revoked: row.get("is_revoked")?,
        skill_source: row.get("skill_source")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}

fn read_reference(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillReference> {
    Ok(SkillReference {
        id: row.get(0)?,
        skill_id: row.get(1)?,
        reference_path: row.get(2)?,
        reference_kind: enum_from("reference_kind", &row.get::<_, String>(3)?)?,
        reference_content: row.get(4)?,
        reference_size: row.get(5)?,
    })
}

fn read_skill_revision(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillRevision> {
    Ok(SkillRevision {
        id: row.get(0)?,
        skill_id: row.get(1)?,
        revision_kind: enum_from("revision_kind", &row.get::<_, String>(2)?)?,
        revision_body: row.get(3)?,
        revision_files: from_json_or_default("revision_files", row.get(4)?)?,
        created_at: row.get(5)?,
    })
}
