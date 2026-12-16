//! 设定与素材文档树。

use rusqlite::params;
use wink_core::Id;
use wink_core::model::Document;

use super::WorkDb;
use crate::Result;

impl WorkDb {
    /// 全部文档节点，按父节点与排序序号。
    /// # Errors
    /// 数据库错误。
    pub fn documents(&self) -> Result<Vec<Document>> {
        let mut statement = self.connection.prepare(
            "SELECT * FROM documents WHERE deleted_at IS NULL ORDER BY COALESCE(parent_id, 0), sort_order, id",
        )?;
        let rows = statement
            .query_map([], read_document)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建文档或文件夹并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_document(&self, parent_id: Option<Id>, is_folder: bool, document_title: &str) -> Result<Document> {
        let order: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM documents WHERE parent_id IS ?1",
            params![parent_id],
            |row| row.get(0),
        )?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO documents (parent_id, sort_order, is_folder, document_title,
                                   created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?6)",
            params![parent_id, order, is_folder, document_title.trim(), now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        let mut statement = self.connection.prepare("SELECT * FROM documents WHERE id = ?1")?;
        Ok(statement.query_row(params![id], read_document)?)
    }

    /// 保存文档的标题与正文。
    /// # Errors
    /// 数据库错误。
    pub fn update_document(&self, document: &Document) -> Result<()> {
        self.connection.execute(
            "UPDATE documents SET document_title = ?2, document_content = ?3, updated_at = ?4,
                    updated_by = ?5, remark = ?6 WHERE id = ?1",
            params![
                document.id,
                document.document_title.trim(),
                document.document_content,
                wink_core::now_ms(),
                crate::actor_or_user(&document.updated_by),
                document.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除文档：软删除，子节点一并软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_document(&self, id: Id) -> Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let now = wink_core::now_ms();
        let actor = wink_core::Actor::User.label();
        transaction.execute(
            "UPDATE documents SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE documents SET deleted_at = ?2, updated_at = ?2, updated_by = ?3
             WHERE parent_id = ?1 AND deleted_at IS NULL",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

fn read_document(row: &rusqlite::Row<'_>) -> rusqlite::Result<Document> {
    let audit = crate::Audit::read(row)?;
    Ok(Document {
        id: row.get("id")?,
        parent_id: row.get("parent_id")?,
        sort_order: row.get("sort_order")?,
        is_folder: row.get("is_folder")?,
        document_title: row.get("document_title")?,
        document_content: row.get("document_content")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
