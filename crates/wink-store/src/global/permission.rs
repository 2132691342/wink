//! 工具权限规则。

use rusqlite::params;
use wink_core::Id;
use wink_core::ai::{PermissionScope, ToolPermission};

use super::Store;
use crate::{Result, enum_from, enum_text};

impl Store {
    /// 全部工具权限规则。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn tool_permissions(&self) -> Result<Vec<ToolPermission>> {
        let mut statement = self.connection.prepare(
            "SELECT tool_name, tool_action, permission_decision, permission_scope, permission_scope_id FROM tool_permissions",
        )?;
        let rows = statement
            .query_map([], |row| {
                Ok(ToolPermission {
                    tool_name: row.get(0)?,
                    tool_action: row.get(1)?,
                    permission_decision: enum_from("permission_decision", &row.get::<_, String>(2)?)?,
                    permission_scope: enum_from("permission_scope", &row.get::<_, String>(3)?)?,
                    permission_scope_id: row.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 写入一条权限规则；同一工具、动作、范围下的规则被覆盖。
    /// # Errors
    /// 数据库错误。
    pub fn set_tool_permission(&self, rule: &ToolPermission) -> Result<()> {
        // 主键里有 NULL 时 SQLite 的冲突判断不生效，先删后插。
        self.connection.execute(
            "DELETE FROM tool_permissions
             WHERE tool_name = ?1 AND tool_action = ?2 AND permission_scope = ?3 AND permission_scope_id IS ?4",
            params![
                rule.tool_name,
                rule.tool_action,
                enum_text(&rule.permission_scope),
                rule.permission_scope_id
            ],
        )?;
        self.connection.execute(
            "INSERT INTO tool_permissions (tool_name, tool_action, permission_decision, permission_scope, permission_scope_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                rule.tool_name,
                rule.tool_action,
                enum_text(&rule.permission_decision),
                enum_text(&rule.permission_scope),
                rule.permission_scope_id
            ],
        )?;
        Ok(())
    }

    /// 删除一条权限规则（回到默认的「询问」）。
    /// # Errors
    /// 数据库错误。
    pub fn clear_tool_permission(
        &self,
        tool_name: &str,
        tool_action: &str,
        permission_scope: PermissionScope,
        permission_scope_id: Option<Id>,
    ) -> Result<()> {
        self.connection.execute(
            "DELETE FROM tool_permissions
             WHERE tool_name = ?1 AND tool_action = ?2 AND permission_scope = ?3 AND permission_scope_id IS ?4",
            params![
                tool_name,
                tool_action,
                enum_text(&permission_scope),
                permission_scope_id
            ],
        )?;
        Ok(())
    }
}
