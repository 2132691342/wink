//! 作品级硬约束规则。

use rusqlite::params;
use wink_core::Id;
use wink_core::ai::AgentRule;

use super::WorkDb;
use crate::Result;

impl WorkDb {
    /// 全部规则，按排序序号。
    /// # Errors
    /// 数据库错误。
    pub fn rules(&self) -> Result<Vec<AgentRule>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM agent_rules WHERE deleted_at IS NULL ORDER BY sort_order, id")?;
        let rows = statement
            .query_map([], read_rule)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建规则并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_rule(&self, rule_name: &str, rule_content: &str) -> Result<AgentRule> {
        let order: i64 =
            self.connection
                .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM agent_rules", [], |row| {
                    row.get(0)
                })?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO agent_rules (rule_name, rule_content, sort_order, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?4, ?5)",
            params![rule_name.trim(), rule_content, order, now, actor],
        )?;
        Ok(AgentRule {
            id: self.connection.last_insert_rowid(),
            rule_name: rule_name.trim().to_owned(),
            rule_content: rule_content.to_owned(),
            is_enabled: true,
            sort_order: order,
            created_at: now,
            created_by: actor.to_owned(),
            updated_at: now,
            updated_by: actor.to_owned(),
            deleted_at: None,
            remark: String::new(),
        })
    }

    /// 保存规则。
    /// # Errors
    /// 数据库错误。
    pub fn update_rule(&self, rule: &AgentRule) -> Result<()> {
        self.connection.execute(
            "UPDATE agent_rules SET rule_name = ?2, rule_content = ?3, is_enabled = ?4, sort_order = ?5,
                    updated_at = ?6, updated_by = ?7, remark = ?8 WHERE id = ?1",
            params![
                rule.id,
                rule.rule_name.trim(),
                rule.rule_content,
                rule.is_enabled,
                rule.sort_order,
                wink_core::now_ms(),
                crate::actor_or_user(&rule.updated_by),
                rule.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除规则：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_rule(&self, id: Id) -> Result<()> {
        self.connection.execute(
            "UPDATE agent_rules SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, wink_core::now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }
}

fn read_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<AgentRule> {
    let audit = crate::Audit::read(row)?;
    Ok(AgentRule {
        id: row.get("id")?,
        rule_name: row.get("rule_name")?,
        rule_content: row.get("rule_content")?,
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
