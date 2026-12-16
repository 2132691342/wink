//! 作品与书架集合。

use std::path::PathBuf;

use rusqlite::{OptionalExtension, params};
use wink_core::model::{Collection, Work, WorkStatus};
use wink_core::{Id, now_ms};

use super::Store;
use crate::{Error, Result, conv, enum_from, enum_text, json_list, json_text, migrate, path_from, path_text};

impl Store {
    /// 全部作品，最近修改的在前。
    /// # Errors
    /// 见 [`Store::works_filtered`]。
    pub fn works(&self) -> Result<Vec<Work>> {
        self.works_filtered(None, None)
    }

    /// 按状态与集合筛选作品，最近修改的在前。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn works_filtered(&self, work_status: Option<WorkStatus>, collection_id: Option<Id>) -> Result<Vec<Work>> {
        let mut sql = String::from("SELECT w.* FROM works w");
        let mut args: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();
        if let Some(collection_id) = collection_id {
            sql.push_str(" JOIN collection_members m ON m.work_id = w.id AND m.collection_id = ?");
            args.push(Box::new(collection_id));
        }
        sql.push_str(" WHERE w.deleted_at IS NULL");
        if let Some(work_status) = work_status {
            sql.push_str(" AND w.work_status = ?");
            args.push(Box::new(enum_text(&work_status)));
        }
        sql.push_str(" ORDER BY w.updated_at DESC, w.id DESC");
        let mut statement = self.connection.prepare(&sql)?;
        let refs: Vec<&dyn rusqlite::ToSql> = args.iter().map(AsRef::as_ref).collect();
        let rows = statement
            .query_map(refs.as_slice(), read_work)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 作品 `id`；已删除的作品读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn work(&self, id: Id) -> Result<Option<Work>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM works WHERE id = ?1 AND deleted_at IS NULL")?;
        let work = statement.query_row(params![id], read_work).optional()?;
        Ok(work)
    }

    /// 新建作品并返回它；同时创建它的作品库。
    /// # Errors
    /// 数据库错误，或作品库无法创建。
    pub fn create_work(&self, work_title: &str, author_name: &str) -> Result<Work> {
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO works (work_title, author_name, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?3, ?4)",
            params![work_title.trim(), author_name.trim(), now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        // 作品库随作品一起建好，之后 open_work 只需迁移。
        let connection = self.paths.open_work(id)?;
        migrate::migrate_work(&connection)?;
        drop(connection);
        self.work(id)?
            .ok_or_else(|| Error::Data(format!("作品 {id} 创建后读不到")))
    }

    /// 保存作品的可编辑字段（书名、作者、简介、状态、来源、分类、标签、封面）。
    /// # Errors
    /// 数据库错误。
    pub fn update_work(&self, work: &Work) -> Result<()> {
        self.connection.execute(
            "UPDATE works SET work_title = ?2, author_name = ?3, work_synopsis = ?4, work_status = ?5, work_origin = ?6,
                    work_category = ?7, work_tags = ?8, cover_path = ?9, word_count = ?10, updated_at = ?11,
                    updated_by = ?12, remark = ?13
             WHERE id = ?1",
            params![
                work.id,
                work.work_title.trim(),
                work.author_name.trim(),
                work.work_synopsis,
                enum_text(&work.work_status),
                enum_text(&work.work_origin),
                work.work_category,
                json_text(&work.work_tags),
                path_text(work.cover_path.as_deref()),
                work.word_count,
                now_ms(),
                crate::actor_or_user(&work.updated_by),
                work.remark,
            ],
        )?;
        Ok(())
    }

    /// 删除作品：软删除，同时真删它的作品库文件（一部作品可能几百 MB，留着占地方）。
    /// # Errors
    /// 数据库错误，或作品库文件无法删除。
    pub fn delete_work(&self, id: Id) -> Result<()> {
        let now = now_ms();
        self.connection.execute(
            "UPDATE works SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, wink_core::Actor::User.label()],
        )?;
        let path = self.paths.work_db(id);
        for suffix in ["", "-wal", "-shm"] {
            let file = PathBuf::from(format!("{}{suffix}", path.display()));
            match std::fs::remove_file(&file) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// 把作品的全书字数重算为各章字数之和。
    /// # Errors
    /// 数据库错误。
    pub fn refresh_word_count(&self, work_id: Id) -> Result<i64> {
        let path = self.paths.work_db(work_id);
        if !path.exists() {
            return Ok(0);
        }
        let connection = self.paths.open_work(work_id)?;
        let total: i64 = connection.query_row(
            "SELECT COALESCE(SUM(word_count), 0) FROM chapters WHERE chapter_kind != 'volume'",
            [],
            |row| row.get(0),
        )?;
        self.connection.execute(
            "UPDATE works SET word_count = ?2, updated_at = ?3 WHERE id = ?1",
            params![work_id, total, now_ms()],
        )?;
        Ok(total)
    }

    /// 全部集合，按排序序号。
    /// # Errors
    /// 数据库错误。
    pub fn collections(&self) -> Result<Vec<Collection>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM collections WHERE deleted_at IS NULL ORDER BY sort_order, id")?;
        let rows = statement
            .query_map([], read_collection)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 新建集合并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_collection(&self, collection_name: &str) -> Result<Collection> {
        let next: i64 =
            self.connection
                .query_row("SELECT COALESCE(MAX(sort_order), -1) + 1 FROM collections", [], |row| {
                    row.get(0)
                })?;
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO collections (collection_name, sort_order, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?4, ?3, ?4)",
            params![collection_name.trim(), next, now, actor],
        )?;
        Ok(Collection {
            id: self.connection.last_insert_rowid(),
            collection_name: collection_name.trim().to_owned(),
            sort_order: next,
            created_at: now,
            created_by: actor.to_owned(),
            updated_at: now,
            updated_by: actor.to_owned(),
            deleted_at: None,
            remark: String::new(),
        })
    }

    /// 重命名集合。
    /// # Errors
    /// 数据库错误。
    pub fn rename_collection(&self, id: Id, collection_name: &str) -> Result<()> {
        self.connection.execute(
            "UPDATE collections SET collection_name = ?2, updated_at = ?3, updated_by = ?4 WHERE id = ?1",
            params![id, collection_name.trim(), now_ms(), wink_core::Actor::User.label()],
        )?;
        Ok(())
    }

    /// 删除集合（作品本身保留）。集合是纯分组、没有恢复价值，所以硬删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_collection(&self, id: Id) -> Result<()> {
        self.connection
            .execute("DELETE FROM collections WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// 把作品加入集合。
    /// # Errors
    /// 数据库错误。
    pub fn add_to_collection(&self, collection_id: Id, work_id: Id) -> Result<()> {
        let next: i64 = self.connection.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM collection_members WHERE collection_id = ?1",
            params![collection_id],
            |row| row.get(0),
        )?;
        self.connection.execute(
            "INSERT OR IGNORE INTO collection_members (collection_id, work_id, sort_order) VALUES (?1, ?2, ?3)",
            params![collection_id, work_id, next],
        )?;
        Ok(())
    }

    /// 把作品移出集合。
    /// # Errors
    /// 数据库错误。
    pub fn remove_from_collection(&self, collection_id: Id, work_id: Id) -> Result<()> {
        self.connection.execute(
            "DELETE FROM collection_members WHERE collection_id = ?1 AND work_id = ?2",
            params![collection_id, work_id],
        )?;
        Ok(())
    }

    /// 作品所属的集合标识。
    /// # Errors
    /// 数据库错误。
    pub fn collections_of(&self, work_id: Id) -> Result<Vec<Id>> {
        let mut statement = self
            .connection
            .prepare("SELECT collection_id FROM collection_members WHERE work_id = ?1 ORDER BY sort_order")?;
        let ids = statement
            .query_map(params![work_id], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids)
    }
}

fn read_work(row: &rusqlite::Row<'_>) -> rusqlite::Result<Work> {
    let audit = crate::Audit::read(row)?;
    Ok(Work {
        id: row.get("id")?,
        work_title: row.get("work_title")?,
        author_name: row.get("author_name")?,
        work_synopsis: row.get("work_synopsis")?,
        work_status: enum_from("work_status", &row.get::<_, String>("work_status")?)?,
        work_origin: enum_from("work_origin", &row.get::<_, String>("work_origin")?)?,
        work_category: row.get("work_category")?,
        work_tags: json_list("work_tags", row.get("work_tags")?).map_err(conv)?,
        cover_path: path_from(row.get("cover_path")?),
        word_count: row.get("word_count")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}

fn read_collection(row: &rusqlite::Row<'_>) -> rusqlite::Result<Collection> {
    let audit = crate::Audit::read(row)?;
    Ok(Collection {
        id: row.get("id")?,
        collection_name: row.get("collection_name")?,
        sort_order: row.get("sort_order")?,
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
