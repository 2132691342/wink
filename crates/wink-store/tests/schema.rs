//! 库结构与迁移。
//!
//! 这是最容易出事的地方：结构写错了，用户的书就没了。所以表清单、外键级联、
//! 唯一约束和迁移的原子性都要钉死。

use wink_store::migrate::{apply, current_version, integrity_check, migrate_global, migrate_work};
use wink_store::schema::{GLOBAL_1, GLOBAL_V2, WORK_1, WORK_V2};

/// 执行一批迁移脚本。
fn run(connection: &rusqlite::Connection, migrations: &[(i64, &str)]) {
    for (_, sql) in migrations {
        connection.execute_batch(sql).unwrap();
    }
}

/// 全部表名。
fn tables(connection: &rusqlite::Connection) -> Vec<String> {
    let mut statement = connection
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// 某张表的全部列名。
fn columns(connection: &rusqlite::Connection, table_name: &str) -> Vec<String> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT name FROM pragma_table_info('{table_name}') ORDER BY cid"
        ))
        .unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// 两个库的建表脚本覆盖了各自需要的全部表。
#[test]
fn both_schemas_create_every_table() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, GLOBAL_1)]);
    let global_tables = tables(&connection);
    for expected in [
        "works",
        "collections",
        "collection_members",
        "providers",
        "models",
        "slots",
        "agents",
        "tool_permissions",
        "usage_records",
        "settings",
        "app_state",
    ] {
        assert!(
            global_tables.iter().any(|table_name| table_name == expected),
            "全局库缺少表 {expected}：{global_tables:?}"
        );
    }

    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, WORK_1)]);
    let work_tables = tables(&connection);
    for expected in [
        "outline",
        "beats",
        "chapters",
        "characters",
        "entities",
        "relations",
        "foreshadowings",
        "documents",
        "revisions",
        "story_states",
        "sessions",
        "messages",
        "agent_rules",
        "skills",
        "skill_references",
        "skill_revisions",
        "memories",
        "tasks",
        "tips",
    ] {
        assert!(
            work_tables.iter().any(|table_name| table_name == expected),
            "作品库缺少表 {expected}：{work_tables:?}"
        );
    }
}

/// 外键级联：删卷连带删子章与版本记录。
#[test]
fn deleting_a_chapter_cascades_to_its_children_and_revisions() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    run(&connection, &[(1, WORK_1)]);
    connection
        .execute(
            "INSERT INTO chapters (id, chapter_title, created_at, updated_at) VALUES (1, '卷', 0, 0)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO chapters (id, parent_id, chapter_title, created_at, updated_at) VALUES (2, 1, '章', 0, 0)",
            [],
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO revisions (chapter_id, revision_content, created_at) VALUES (2, '正文', 0)",
            [],
        )
        .unwrap();
    connection.execute("DELETE FROM chapters WHERE id = 1", []).unwrap();
    let chapters: i64 = connection
        .query_row("SELECT COUNT(*) FROM chapters", [], |r| r.get(0))
        .unwrap();
    let revisions: i64 = connection
        .query_row("SELECT COUNT(*) FROM revisions", [], |r| r.get(0))
        .unwrap();
    assert_eq!((chapters, revisions), (0, 0));
}

/// 唯一约束：一部作品里调用名不能重复。
#[test]
fn a_skill_call_name_is_unique_within_a_work() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, WORK_1)]);
    let insert = "INSERT INTO skills (call_name, skill_name, created_at, updated_at) VALUES ('a', 'A', 0, 0)";
    connection.execute(insert, []).unwrap();
    assert!(connection.execute(insert, []).is_err());
}

/// 第二版迁移给每张表补上审计与软删的列。
#[test]
fn the_second_migration_adds_the_audit_columns() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, GLOBAL_1)]);
    run(&connection, &[(2, GLOBAL_V2)]);
    for table_name in ["works", "collections", "providers", "models", "agents"] {
        let columns = columns(&connection, table_name);
        for expected in [
            "created_at",
            "created_by",
            "updated_at",
            "updated_by",
            "deleted_at",
            "remark",
        ] {
            assert!(
                columns.iter().any(|column| column == expected),
                "{table_name} 缺少 {expected}：{columns:?}"
            );
        }
    }

    let connection = rusqlite::Connection::open_in_memory().unwrap();
    run(&connection, &[(1, WORK_1)]);
    run(&connection, &[(2, WORK_V2)]);
    for table_name in [
        "chapters",
        "characters",
        "entities",
        "relations",
        "foreshadowings",
        "documents",
        "skills",
        "memories",
        "tasks",
        "agent_rules",
    ] {
        let columns = columns(&connection, table_name);
        for expected in [
            "created_at",
            "created_by",
            "updated_at",
            "updated_by",
            "deleted_at",
            "remark",
        ] {
            assert!(
                columns.iter().any(|column| column == expected),
                "{table_name} 缺少 {expected}：{columns:?}"
            );
        }
    }
}

/// 迁移的原子性：一条脚本失败，整个事务回滚，库保持原样。
#[test]
fn a_failing_migration_leaves_the_database_untouched() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    let migrations = [
        (1, "CREATE TABLE a (id INTEGER);"),
        (2, "CREATE TABLE b (id INTEGER); SYNTAX ERROR"),
    ];
    assert!(apply(&connection, &migrations).is_err());
    assert_eq!(current_version(&connection).unwrap(), 0);
    for table_name in ["a", "b"] {
        let exists: Option<String> = connection
            .query_row("SELECT name FROM sqlite_master WHERE name = ?1", [table_name], |row| {
                row.get(0)
            })
            .ok();
        assert_eq!(exists, None, "表 {table_name} 不该留下");
    }
}

/// 迁移只跑一次，之后的脚本按序号依次执行。
#[test]
fn migrations_run_once_and_in_order() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    assert_eq!(current_version(&connection).unwrap(), 0);
    assert_eq!(migrate_global(&connection).unwrap(), 2);
    assert_eq!(current_version(&connection).unwrap(), 2);
    assert_eq!(migrate_global(&connection).unwrap(), 0);
    assert_eq!(integrity_check(&connection).unwrap(), "ok");

    let connection = rusqlite::Connection::open_in_memory().unwrap();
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

/// 全局库与作品库各记各的迁移序号，互不干扰。
#[test]
fn work_and_global_databases_migrate_independently() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    migrate_global(&connection).unwrap();
    migrate_work(&connection).unwrap();
    let global_only: i64 = connection
        .query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'works'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(global_only, 1);
}
