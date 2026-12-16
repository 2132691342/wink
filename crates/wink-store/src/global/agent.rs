//! 智能体人格：作品级的条目覆盖同名的全局条目。

use rusqlite::params;
use wink_core::Id;
use wink_core::ai::{Agent, Scope};

use super::Store;
use crate::{Error, Result, conv, enum_from, enum_text, json_list, json_text};

impl Store {
    /// 适用于作品 `work_id` 的智能体：全局的，加上该作品自己的（作品级覆盖同名的全局项）。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn agents(&self, work_id: Option<Id>) -> Result<Vec<Agent>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM agents WHERE deleted_at IS NULL AND (agent_scope = 'global' OR (agent_scope = 'work' AND work_id = ?1))
             ORDER BY sort_order, id",
        )?;
        let all = statement
            .query_map(params![work_id], read_agent)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let work_names: Vec<String> = all
            .iter()
            .filter(|agent| agent.agent_scope == Scope::Work)
            .map(|agent| agent.agent_name.clone())
            .collect();
        let kept = all
            .into_iter()
            .filter(|agent| agent.agent_scope == Scope::Work || !work_names.contains(&agent.agent_name))
            .collect();
        Ok(kept)
    }

    /// 新建智能体并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_agent(&self, agent: &Agent) -> Result<Agent> {
        let now = wink_core::now_ms();
        let actor = crate::actor_or_user(&agent.created_by);
        self.connection.execute(
            "INSERT INTO agents (agent_scope, work_id, agent_name, agent_description, system_prompt, agent_role,
                    is_enabled, model_id, tool_allowlist, is_builtin, agent_slug, sort_order, created_at, created_by,
                    updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?13, ?14)",
            params![
                enum_text(&agent.agent_scope),
                agent.work_id,
                agent.agent_name.trim(),
                agent.agent_description,
                agent.system_prompt,
                enum_text(&agent.agent_role),
                agent.is_enabled,
                agent.model_id,
                json_text(&agent.tool_allowlist),
                agent.is_builtin,
                agent.agent_slug,
                agent.sort_order,
                now,
                actor,
            ],
        )?;
        let id = self.connection.last_insert_rowid();
        Ok(Agent {
            id,
            created_at: now,
            created_by: actor.clone(),
            updated_at: now,
            updated_by: actor,
            ..agent.clone()
        })
    }

    /// 保存智能体。
    /// # Errors
    /// 数据库错误。
    pub fn update_agent(&self, agent: &Agent) -> Result<()> {
        self.connection.execute(
            "UPDATE agents SET agent_scope = ?2, work_id = ?3, agent_name = ?4, agent_description = ?5,
                    system_prompt = ?6, agent_role = ?7, is_enabled = ?8, model_id = ?9, tool_allowlist = ?10,
                    is_builtin = ?11, agent_slug = ?12, sort_order = ?13, updated_at = ?14, updated_by = ?15, remark = ?16
             WHERE id = ?1",
            params![
                agent.id,
                enum_text(&agent.agent_scope),
                agent.work_id,
                agent.agent_name.trim(),
                agent.agent_description,
                agent.system_prompt,
                enum_text(&agent.agent_role),
                agent.is_enabled,
                agent.model_id,
                json_text(&agent.tool_allowlist),
                agent.is_builtin,
                agent.agent_slug,
                agent.sort_order,
                wink_core::now_ms(),
                crate::actor_or_user(&agent.updated_by),
                agent.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除智能体：软删除。内置智能体不能删除（应改为禁用或恢复默认）。
    /// # Errors
    /// 数据库错误，或尝试删除内置智能体。
    pub fn delete_agent(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        let deleted = self.connection.execute(
            "UPDATE agents SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1 AND is_builtin = 0",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        if deleted == 0 {
            return Err(Error::Data("内置智能体不能删除，可以禁用或恢复默认".to_owned()));
        }
        Ok(())
    }
}

fn read_agent(row: &rusqlite::Row<'_>) -> rusqlite::Result<Agent> {
    let audit = crate::Audit::read(row)?;
    Ok(Agent {
        id: row.get("id")?,
        agent_scope: enum_from("agent_scope", &row.get::<_, String>("agent_scope")?)?,
        work_id: row.get("work_id")?,
        agent_name: row.get("agent_name")?,
        agent_description: row.get("agent_description")?,
        system_prompt: row.get("system_prompt")?,
        agent_role: enum_from("agent_role", &row.get::<_, String>("agent_role")?)?,
        is_enabled: row.get("is_enabled")?,
        model_id: row.get("model_id")?,
        tool_allowlist: json_list("tool_allowlist", row.get("tool_allowlist")?).map_err(conv)?,
        is_builtin: row.get("is_builtin")?,
        agent_slug: row.get("agent_slug")?,
        sort_order: row.get("sort_order")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
