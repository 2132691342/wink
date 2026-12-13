//! 迁移：按序号执行还没执行过的建表脚本。每个库都有一张 `schema_migrations` 表，记录已执行的序号。
//! 迁移在事务里执行：失败时回滚，库保持在上一个版本。

use rusqlite::{Connection, OptionalExtension};

use crate::{Result, schema};

/// 建迁移记录表。
fn ensure_table(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
             version    INTEGER PRIMARY KEY,
             applied_at INTEGER NOT NULL
         );",
    )?;
    Ok(())
}

/// 已执行的最大序号；没有任何迁移时为 0。
/// # Errors
/// 迁移记录表无法创建，或读取失败。
pub fn current_version(connection: &Connection) -> Result<i64> {
    ensure_table(connection)?;
    let version = connection.query_row("SELECT COALESCE(MAX(version), 0) FROM schema_migrations", [], |row| {
        row.get(0)
    })?;
    Ok(version)
}

/// 执行 `migrations` 中序号大于已执行序号的脚本，返回执行的脚本数。
///
/// 所有待执行的脚本放在同一个事务里：迁移要么全部生效，要么全部不生效。
/// 事务用 `Immediate` 立刻拿到写锁，并在锁内重新读一次已执行序号，
/// 这样两个进程同时打开同一个库时，后到的那个会看到前一个已经做完，不会重复建列。
/// # Errors
/// 任何一条脚本失败：事务回滚，库保持原样。
pub fn apply(connection: &Connection, migrations: &[(i64, &str)]) -> Result<usize> {
    ensure_table(connection)?;
    let current = current_version(connection)?;
    let pending: Vec<(i64, &str)> = migrations
        .iter()
        .filter(|(version, _)| *version > current)
        .copied()
        .collect();
    if pending.is_empty() {
        return Ok(0);
    }
    let transaction = connection.unchecked_transaction()?;
    // 拿到写锁后再读一次：等锁期间别的连接可能已经迁移过。
    let current = current_version(&transaction)?;
    let mut applied = 0;
    for (version, sql) in pending {
        if version <= current {
            continue;
        }
        transaction.execute_batch(sql)?;
        transaction.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            rusqlite::params![version, wink_core::now_ms()],
        )?;
        applied += 1;
    }
    transaction.commit()?;
    Ok(applied)
}

/// 把全局库迁移到最新结构。
/// # Errors
/// 见 [`apply`]。
pub fn migrate_global(connection: &Connection) -> Result<usize> {
    apply(connection, &[(1, schema::GLOBAL_1), (2, schema::GLOBAL_V2)])
}

/// 把作品库迁移到最新结构。
/// # Errors
/// 见 [`apply`]。
pub fn migrate_work(connection: &Connection) -> Result<usize> {
    apply(connection, &[(1, schema::WORK_1), (2, schema::WORK_V2)])
}

/// 数据库的完整性检查结果：空表示完好。
/// # Errors
/// 检查本身无法执行。
pub fn integrity_check(connection: &Connection) -> Result<String> {
    let mut statement = connection.prepare("PRAGMA integrity_check")?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.join("\n"))
}

/// 用户版本号（`PRAGMA user_version`），给外部工具判断库结构用。
/// # Errors
/// 读取失败。
pub fn user_version(connection: &Connection) -> Result<i64> {
    let version = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .optional()?
        .unwrap_or(0);
    Ok(version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_database_runs_every_migration_once() {
        let connection = Connection::open_in_memory().unwrap();
        assert_eq!(current_version(&connection).unwrap(), 0);
        assert_eq!(migrate_global(&connection).unwrap(), 2);
        assert_eq!(current_version(&connection).unwrap(), 2);
        assert_eq!(migrate_global(&connection).unwrap(), 0);
        assert_eq!(integrity_check(&connection).unwrap(), "ok");
    }

    #[test]
    fn a_failing_migration_leaves_the_database_untouched() {
        let connection = Connection::open_in_memory().unwrap();
        let migrations = [
            (1, "CREATE TABLE a (id INTEGER);"),
            (2, "CREATE TABLE b (id INTEGER); SYNTAX ERROR"),
        ];
        assert!(apply(&connection, &migrations).is_err());
        // 所有脚本在同一个事务里：第二条失败，第一条也一起回滚。
        assert_eq!(current_version(&connection).unwrap(), 0);
        for table_name in ["a", "b"] {
            let exists: Option<String> = connection
                .query_row("SELECT name FROM sqlite_master WHERE name = ?1", [table_name], |row| {
                    row.get(0)
                })
                .optional()
                .unwrap();
            assert_eq!(exists, None, "表 {table_name} 不该留下");
        }
    }

    #[test]
    fn later_migrations_run_after_earlier_ones() {
        let connection = Connection::open_in_memory().unwrap();
        apply(&connection, &[(1, "CREATE TABLE a (id INTEGER);")]).unwrap();
        apply(
            &connection,
            &[
                (1, "CREATE TABLE a (id INTEGER);"),
                (2, "ALTER TABLE a ADD COLUMN work_title TEXT;"),
            ],
        )
        .unwrap();
        connection
            .execute("INSERT INTO a (id, work_title) VALUES (1, 'x')", [])
            .unwrap();
        assert_eq!(current_version(&connection).unwrap(), 2);
    }

    #[test]
    fn work_and_global_databases_migrate_independently() {
        let connection = Connection::open_in_memory().unwrap();
        migrate_global(&connection).unwrap();
        migrate_work(&connection).unwrap();
        let global_only: i64 = connection
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'works'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(global_only, 1);
    }
}
