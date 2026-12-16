//! 自动化工作流：工作流、节点与运行记录。

use rusqlite::{OptionalExtension, params};
use wink_core::Id;
use wink_core::workflow::{Workflow, WorkflowNode, WorkflowNodeKind, WorkflowRun, WorkflowRunStatus};

use super::WorkDb;
use crate::{Error, Result, enum_from, enum_text};

impl WorkDb {
    /// 全部工作流，按排序序号。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflows(&self) -> Result<Vec<Workflow>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM workflows WHERE deleted_at IS NULL ORDER BY sort_order, id")?;
        let rows = statement
            .query_map([], read_workflow)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 工作流 `id`；已删除的读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflow(&self, id: Id) -> Result<Option<Workflow>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM workflows WHERE id = ?1 AND deleted_at IS NULL")?;
        let workflow = statement.query_row(params![id], read_workflow).optional()?;
        Ok(workflow)
    }

    /// 新建工作流并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_workflow(&self, workflow_name: &str, workflow_description: &str) -> Result<Workflow> {
        let order: i64 =
            self.connection
                .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM workflows", [], |row| {
                    row.get(0)
                })?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO workflows (workflow_name, workflow_description, target_chapter_count, sort_order,
                    created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, 3, ?3, ?4, ?5, ?4, ?5)",
            params![workflow_name.trim(), workflow_description.trim(), order, now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.workflow(id)?
            .ok_or_else(|| Error::Data(format!("工作流 {id} 创建后读不到")))
    }

    /// 保存工作流的基本字段。
    /// # Errors
    /// 数据库错误。
    pub fn update_workflow(&self, workflow: &Workflow) -> Result<()> {
        self.connection.execute(
            "UPDATE workflows SET workflow_name = ?2, workflow_description = ?3, target_chapter_count = ?4,
                    is_enabled = ?5, sort_order = ?6, updated_at = ?7, updated_by = ?8, remark = ?9
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                workflow.id,
                workflow.workflow_name.trim(),
                workflow.workflow_description,
                workflow.target_chapter_count.clamp(1, 999),
                workflow.is_enabled,
                workflow.sort_order,
                wink_core::now_ms(),
                crate::actor_or_user(&workflow.updated_by),
                workflow.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除工作流：软删除，节点与运行记录一并隐藏。
    /// # Errors
    /// 数据库错误。
    pub fn delete_workflow(&self, id: Id) -> Result<()> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        let transaction = self.connection.unchecked_transaction()?;
        transaction.execute(
            "UPDATE workflows SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE workflow_nodes SET deleted_at = ?2, updated_at = ?2, updated_by = ?3
             WHERE workflow_id = ?1 AND deleted_at IS NULL",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE workflow_runs SET deleted_at = ?2, updated_at = ?2, updated_by = ?3
             WHERE workflow_id = ?1 AND deleted_at IS NULL",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// 工作流 `workflow_id` 的全部节点，按执行顺序。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflow_nodes(&self, workflow_id: Id) -> Result<Vec<WorkflowNode>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM workflow_nodes WHERE workflow_id = ?1 AND deleted_at IS NULL ORDER BY sort_order, id",
        )?;
        let rows = statement
            .query_map(params![workflow_id], read_node)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新增一个节点并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_workflow_node(&self, workflow_id: Id, node_kind: WorkflowNodeKind) -> Result<WorkflowNode> {
        let order: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM workflow_nodes WHERE workflow_id = ?1",
            params![workflow_id],
            |row| row.get(0),
        )?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        let node_title = format!("{}节点", node_kind.label());
        self.connection.execute(
            "INSERT INTO workflow_nodes (workflow_id, sort_order, node_kind, node_title, node_word_count,
                    is_auto_fix, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, 2000, 1, ?5, ?6, ?5, ?6)",
            params![workflow_id, order, enum_text(&node_kind), node_title, now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.workflow_node(id)?
            .ok_or_else(|| Error::Data(format!("工作流节点 {id} 创建后读不到")))
    }

    /// 节点 `id`；已删除的读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflow_node(&self, id: Id) -> Result<Option<WorkflowNode>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM workflow_nodes WHERE id = ?1 AND deleted_at IS NULL")?;
        let node = statement.query_row(params![id], read_node).optional()?;
        Ok(node)
    }

    /// 保存节点。
    /// # Errors
    /// 数据库错误。
    pub fn update_workflow_node(&self, node: &WorkflowNode) -> Result<()> {
        self.connection.execute(
            "UPDATE workflow_nodes SET sort_order = ?2, node_kind = ?3, node_title = ?4, node_content = ?5,
                    node_word_count = ?6, is_auto_fix = ?7, is_enabled = ?8, updated_at = ?9, updated_by = ?10,
                    remark = ?11
             WHERE id = ?1 AND deleted_at IS NULL",
            params![
                node.id,
                node.sort_order,
                enum_text(&node.node_kind),
                node.node_title.trim(),
                node.node_content,
                node.node_word_count.clamp(100, 50_000),
                node.is_auto_fix,
                node.is_enabled,
                wink_core::now_ms(),
                crate::actor_or_user(&node.updated_by),
                node.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除节点：软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_workflow_node(&self, id: Id) -> Result<()> {
        self.connection.execute(
            "UPDATE workflow_nodes SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, wink_core::now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }

    /// 把节点按 `ordered_ids` 的顺序重排；不在列表里的节点保持原位不动。
    /// # Errors
    /// 数据库错误。
    pub fn reorder_workflow_nodes(&self, workflow_id: Id, ordered_ids: &[Id]) -> Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        for (index, id) in ordered_ids.iter().enumerate() {
            transaction.execute(
                "UPDATE workflow_nodes SET sort_order = ?3, updated_at = ?4, updated_by = ?5
                 WHERE id = ?1 AND workflow_id = ?2",
                params![id, workflow_id, index as i64, now, actor],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// 新建一次运行记录并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_workflow_run(&self, workflow_id: Id) -> Result<WorkflowRun> {
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::Workflow.label();
        self.connection.execute(
            "INSERT INTO workflow_runs (workflow_id, run_status, run_summary, started_at, created_at, created_by,
                    updated_at, updated_by)
             VALUES (?1, 'running', '', ?2, ?2, ?3, ?2, ?3)",
            params![workflow_id, now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.workflow_run(id)?
            .ok_or_else(|| Error::Data(format!("工作流运行 {id} 创建后读不到")))
    }

    /// 运行记录 `id`。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflow_run(&self, id: Id) -> Result<Option<WorkflowRun>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM workflow_runs WHERE id = ?1 AND deleted_at IS NULL")?;
        let run = statement.query_row(params![id], read_run).optional()?;
        Ok(run)
    }

    /// 工作流 `workflow_id` 的运行记录，最新的在前。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn workflow_runs(&self, workflow_id: Id, limit: usize) -> Result<Vec<WorkflowRun>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM workflow_runs WHERE workflow_id = ?1 AND deleted_at IS NULL
             ORDER BY started_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = statement
            .query_map(params![workflow_id, limit.max(1) as i64], read_run)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 更新一次运行的状态、摘要与结束时间。
    /// # Errors
    /// 数据库错误。
    pub fn finish_workflow_run(&self, id: Id, run_status: WorkflowRunStatus, run_summary: &str) -> Result<()> {
        let now = wink_core::now_ms();
        self.connection.execute(
            "UPDATE workflow_runs SET run_status = ?2, run_summary = ?3, finished_at = ?4, updated_at = ?4,
                    updated_by = ?5 WHERE id = ?1",
            params![
                id,
                enum_text(&run_status),
                run_summary,
                now,
                wink_core::Actor::Workflow.label()
            ],
        )?;
        Ok(())
    }

    /// 中途追加运行摘要（运行过程中每完成一步写一次，界面能实时看到进度）。
    /// # Errors
    /// 数据库错误。
    pub fn append_workflow_run_summary(&self, id: Id, line: &str) -> Result<()> {
        self.connection.execute(
            "UPDATE workflow_runs SET run_summary = CASE WHEN run_summary = '' THEN ?2 ELSE run_summary || char(10) || ?2 END,
                    updated_at = ?3, updated_by = ?4 WHERE id = ?1",
            params![id, line, wink_core::now_ms(), wink_core::Actor::Workflow.label()],
        )?;
        Ok(())
    }
}

fn read_workflow(row: &rusqlite::Row<'_>) -> rusqlite::Result<Workflow> {
    let audit = crate::Audit::read(row)?;
    Ok(Workflow {
        id: row.get("id")?,
        workflow_name: row.get("workflow_name")?,
        workflow_description: row.get("workflow_description")?,
        target_chapter_count: row.get("target_chapter_count")?,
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

fn read_node(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowNode> {
    let audit = crate::Audit::read(row)?;
    Ok(WorkflowNode {
        id: row.get("id")?,
        workflow_id: row.get("workflow_id")?,
        sort_order: row.get("sort_order")?,
        node_kind: enum_from("node_kind", &row.get::<_, String>("node_kind")?)?,
        node_title: row.get("node_title")?,
        node_content: row.get("node_content")?,
        node_word_count: row.get("node_word_count")?,
        is_auto_fix: row.get("is_auto_fix")?,
        is_enabled: row.get("is_enabled")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}

fn read_run(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkflowRun> {
    let audit = crate::Audit::read(row)?;
    Ok(WorkflowRun {
        id: row.get("id")?,
        workflow_id: row.get("workflow_id")?,
        run_status: enum_from("run_status", &row.get::<_, String>("run_status")?)?,
        run_summary: row.get("run_summary")?,
        started_at: row.get("started_at")?,
        finished_at: row.get("finished_at")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
