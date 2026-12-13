//! 数据库结构：全局库与作品库的表定义。
//!
//! 每张表带一个 `schema` 序号，迁移时只执行序号更大的脚本；[`crate::migrate`] 记录已执行的序号。

/// 全局库的第一版迁移脚本：建表。
pub const GLOBAL_1: &str = r#"
CREATE TABLE works (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    work_title      TEXT    NOT NULL DEFAULT '',
    author_name     TEXT    NOT NULL DEFAULT '',
    work_synopsis   TEXT    NOT NULL DEFAULT '',
    work_status     TEXT    NOT NULL DEFAULT 'drafting',
    work_origin     TEXT    NOT NULL DEFAULT 'original',
    work_category   TEXT    NOT NULL DEFAULT '',
    work_tags       TEXT    NOT NULL DEFAULT '[]',
    cover_path      TEXT,
    word_count      INTEGER NOT NULL DEFAULT 0,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE collections (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    collection_name TEXT    NOT NULL,
    sort_order      INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE collection_members (
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    work_id       INTEGER NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    sort_order    INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (collection_id, work_id)
);

CREATE TABLE providers (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    provider_name      TEXT    NOT NULL,
    provider_protocol  TEXT    NOT NULL DEFAULT 'open_ai',
    provider_base_url  TEXT    NOT NULL DEFAULT '',
    provider_api_key   TEXT    NOT NULL DEFAULT '',
    is_enabled         INTEGER NOT NULL DEFAULT 1,
    sort_order         INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE models (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    provider_id         INTEGER NOT NULL REFERENCES providers(id) ON DELETE CASCADE,
    model_name          TEXT    NOT NULL,
    model_label         TEXT    NOT NULL DEFAULT '',
    supports_tools      INTEGER NOT NULL DEFAULT 0,
    supports_streaming  INTEGER NOT NULL DEFAULT 1,
    supports_vision     INTEGER NOT NULL DEFAULT 0,
    supports_reasoning  INTEGER NOT NULL DEFAULT 0,
    UNIQUE (provider_id, model_name)
);

CREATE TABLE slots (
    slot_kind  TEXT    PRIMARY KEY,
    model_id   INTEGER REFERENCES models(id) ON DELETE SET NULL,
    is_enabled INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE agents (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    agent_scope       TEXT    NOT NULL DEFAULT 'global',
    work_id           INTEGER,
    agent_name        TEXT    NOT NULL,
    agent_description TEXT    NOT NULL DEFAULT '',
    system_prompt     TEXT    NOT NULL DEFAULT '',
    agent_role        TEXT    NOT NULL DEFAULT 'writer',
    is_enabled        INTEGER NOT NULL DEFAULT 1,
    model_id          INTEGER REFERENCES models(id) ON DELETE SET NULL,
    tool_allowlist    TEXT    NOT NULL DEFAULT '[]',
    is_builtin        INTEGER NOT NULL DEFAULT 0,
    agent_slug        TEXT    NOT NULL DEFAULT '',
    sort_order        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX agents_scope ON agents(agent_scope, work_id);

CREATE TABLE tool_permissions (
    tool_name            TEXT    NOT NULL,
    tool_action          TEXT    NOT NULL DEFAULT '*',
    permission_decision  TEXT    NOT NULL DEFAULT 'ask',
    permission_scope     TEXT    NOT NULL DEFAULT 'global',
    permission_scope_id  INTEGER,
    PRIMARY KEY (tool_name, tool_action, permission_scope, permission_scope_id)
);

CREATE TABLE usage_records (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    work_id             INTEGER,
    session_id          INTEGER,
    provider_id         INTEGER NOT NULL,
    model_id            INTEGER NOT NULL,
    usage_feature       TEXT    NOT NULL DEFAULT 'chat',
    input_tokens        INTEGER NOT NULL DEFAULT 0,
    output_tokens       INTEGER NOT NULL DEFAULT 0,
    cache_read_tokens   INTEGER NOT NULL DEFAULT 0,
    cache_write_tokens  INTEGER NOT NULL DEFAULT 0,
    reasoning_tokens    INTEGER NOT NULL DEFAULT 0,
    created_at          INTEGER NOT NULL
);
CREATE INDEX usage_created ON usage_records(created_at);

CREATE TABLE settings (
    setting_key    TEXT    PRIMARY KEY,
    setting_value  TEXT    NOT NULL DEFAULT ''
);

CREATE TABLE app_state (
    state_key      TEXT    PRIMARY KEY,
    state_value    TEXT    NOT NULL DEFAULT ''
);
"#;

/// 全局库的第二版迁移：补齐审计字段与软删除。
pub const GLOBAL_V2: &str = r#"
ALTER TABLE works ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE works ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE works ADD COLUMN deleted_at INTEGER;
ALTER TABLE works ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE collections ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE collections ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE collections ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE collections ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE collections ADD COLUMN deleted_at INTEGER;
ALTER TABLE collections ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE providers ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE providers ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE providers ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE providers ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE providers ADD COLUMN deleted_at INTEGER;
ALTER TABLE providers ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE models ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE models ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE models ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE models ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE models ADD COLUMN deleted_at INTEGER;
ALTER TABLE models ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE agents ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE agents ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE agents ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE agents ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE agents ADD COLUMN deleted_at INTEGER;
ALTER TABLE agents ADD COLUMN remark TEXT NOT NULL DEFAULT '';

UPDATE works SET created_at = updated_at WHERE created_at = 0;
UPDATE providers SET created_at = updated_at WHERE created_at = 0;
UPDATE models SET created_at = updated_at WHERE created_at = 0;
UPDATE agents SET created_at = updated_at WHERE created_at = 0;
"#;

/// 作品库的第二版迁移：补齐审计字段与软删除。
pub const WORK_V2: &str = r#"
ALTER TABLE chapters ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE chapters ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE chapters ADD COLUMN deleted_at INTEGER;
ALTER TABLE chapters ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE characters ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE characters ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE characters ADD COLUMN deleted_at INTEGER;
ALTER TABLE characters ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE entities ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE entities ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE entities ADD COLUMN deleted_at INTEGER;
ALTER TABLE entities ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE relations ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE relations ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE relations ADD COLUMN deleted_at INTEGER;
ALTER TABLE relations ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE foreshadowings ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE foreshadowings ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE foreshadowings ADD COLUMN deleted_at INTEGER;

ALTER TABLE documents ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE documents ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE documents ADD COLUMN deleted_at INTEGER;
ALTER TABLE documents ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE skills ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE skills ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE skills ADD COLUMN deleted_at INTEGER;
ALTER TABLE skills ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE memories ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE memories ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE memories ADD COLUMN deleted_at INTEGER;
ALTER TABLE memories ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE tasks ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE tasks ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE tasks ADD COLUMN deleted_at INTEGER;
ALTER TABLE tasks ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE agent_rules ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE agent_rules ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_rules ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE agent_rules ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE agent_rules ADD COLUMN deleted_at INTEGER;
ALTER TABLE agent_rules ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE beats ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE beats ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE beats ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE beats ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE beats ADD COLUMN deleted_at INTEGER;
ALTER TABLE beats ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE outline ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outline ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE outline ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE outline ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE outline ADD COLUMN deleted_at INTEGER;

ALTER TABLE story_states ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE story_states ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE story_states ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE story_states ADD COLUMN deleted_at INTEGER;
ALTER TABLE story_states ADD COLUMN remark TEXT NOT NULL DEFAULT '';

ALTER TABLE tips ADD COLUMN created_by TEXT NOT NULL DEFAULT '';
ALTER TABLE tips ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tips ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
ALTER TABLE tips ADD COLUMN deleted_at INTEGER;
ALTER TABLE tips ADD COLUMN remark TEXT NOT NULL DEFAULT '';

UPDATE chapters SET created_at = updated_at WHERE created_at = 0;
UPDATE characters SET created_at = updated_at WHERE created_at = 0;
UPDATE entities SET created_at = updated_at WHERE created_at = 0;
UPDATE relations SET created_at = updated_at WHERE created_at = 0;
UPDATE foreshadowings SET created_at = updated_at WHERE created_at = 0;
UPDATE documents SET created_at = updated_at WHERE created_at = 0;
UPDATE skills SET created_at = updated_at WHERE created_at = 0;
UPDATE memories SET created_at = updated_at WHERE created_at = 0;
"#;

/// 作品库的第一版迁移脚本：建表。
pub const WORK_1: &str = r#"
CREATE TABLE outline (
    id                INTEGER PRIMARY KEY CHECK (id = 1),
    outline_premise   TEXT NOT NULL DEFAULT '',
    outline_goal      TEXT NOT NULL DEFAULT '',
    outline_conflict  TEXT NOT NULL DEFAULT '',
    outline_stakes    TEXT NOT NULL DEFAULT '',
    outline_payoff    TEXT NOT NULL DEFAULT '',
    remark            TEXT NOT NULL DEFAULT ''
);

CREATE TABLE chapters (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id        INTEGER REFERENCES chapters(id) ON DELETE CASCADE,
    sort_order       INTEGER NOT NULL DEFAULT 0,
    chapter_kind     TEXT    NOT NULL DEFAULT 'chapter',
    chapter_title    TEXT    NOT NULL DEFAULT '',
    chapter_outline  TEXT    NOT NULL DEFAULT '',
    chapter_brief    TEXT    NOT NULL DEFAULT '',
    chapter_content  TEXT    NOT NULL DEFAULT '',
    word_count       INTEGER NOT NULL DEFAULT 0,
    chapter_tension  INTEGER NOT NULL DEFAULT 0,
    chapter_emotion  TEXT    NOT NULL DEFAULT '',
    chapter_events   TEXT    NOT NULL DEFAULT '',
    chapter_status   TEXT    NOT NULL DEFAULT 'draft',
    created_at       INTEGER NOT NULL,
    updated_at       INTEGER NOT NULL
);
CREATE INDEX chapters_parent ON chapters(parent_id, sort_order);

CREATE TABLE beats (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    sort_order          INTEGER NOT NULL DEFAULT 0,
    beat_timepoint      TEXT    NOT NULL DEFAULT '',
    chapter_id          INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    beat_goal           TEXT    NOT NULL DEFAULT '',
    beat_obstacle       TEXT    NOT NULL DEFAULT '',
    beat_result         TEXT    NOT NULL DEFAULT '',
    estimated_chapters  INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE characters (
    id                       INTEGER PRIMARY KEY AUTOINCREMENT,
    character_name           TEXT    NOT NULL,
    character_role           TEXT    NOT NULL DEFAULT '',
    character_gender         TEXT    NOT NULL DEFAULT '',
    character_identity       TEXT    NOT NULL DEFAULT '',
    character_age            TEXT    NOT NULL DEFAULT '',
    character_motive         TEXT    NOT NULL DEFAULT '',
    character_arc            TEXT    NOT NULL DEFAULT '',
    character_appearance     TEXT    NOT NULL DEFAULT '',
    character_biography      TEXT    NOT NULL DEFAULT '',
    character_speech         TEXT    NOT NULL DEFAULT '',
    character_personality    TEXT    NOT NULL DEFAULT '',
    character_behavior_tags  TEXT    NOT NULL DEFAULT '[]',
    current_location         TEXT    NOT NULL DEFAULT '',
    current_injuries         TEXT    NOT NULL DEFAULT '',
    current_possessions      TEXT    NOT NULL DEFAULT '',
    current_abilities        TEXT    NOT NULL DEFAULT '',
    current_emotion          TEXT    NOT NULL DEFAULT '',
    current_goal             TEXT    NOT NULL DEFAULT '',
    public_identity          TEXT    NOT NULL DEFAULT '',
    knowledge_boundary       TEXT    NOT NULL DEFAULT '',
    character_aliases        TEXT    NOT NULL DEFAULT '[]',
    character_groups         TEXT    NOT NULL DEFAULT '[]',
    first_chapter_id         INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    avatar_path              TEXT,
    created_at               INTEGER NOT NULL,
    updated_at               INTEGER NOT NULL
);

CREATE TABLE entities (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_kind        TEXT    NOT NULL,
    entity_name        TEXT    NOT NULL,
    entity_summary     TEXT    NOT NULL DEFAULT '',
    entity_detail      TEXT    NOT NULL DEFAULT '',
    entity_tags        TEXT    NOT NULL DEFAULT '[]',
    parent_id          INTEGER REFERENCES entities(id) ON DELETE SET NULL,
    entity_properties  TEXT    NOT NULL DEFAULT '{}',
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
);
CREATE INDEX entities_kind ON entities(entity_kind, entity_name);

CREATE TABLE relations (
    id                      INTEGER PRIMARY KEY AUTOINCREMENT,
    source_kind             TEXT    NOT NULL,
    source_id               INTEGER NOT NULL,
    target_kind             TEXT    NOT NULL,
    target_id               INTEGER NOT NULL,
    relation_name           TEXT    NOT NULL,
    relation_proof          TEXT    NOT NULL DEFAULT '',
    relation_evidence       TEXT    NOT NULL DEFAULT '',
    established_chapter_id  INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    is_active               INTEGER NOT NULL DEFAULT 1,
    change_reason           TEXT    NOT NULL DEFAULT '',
    created_at              INTEGER NOT NULL,
    updated_at              INTEGER NOT NULL
);
CREATE INDEX relations_source ON relations(source_kind, source_id);
CREATE INDEX relations_target ON relations(target_kind, target_id);

CREATE TABLE foreshadowings (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    foreshadow_title    TEXT    NOT NULL,
    foreshadow_setup    TEXT    NOT NULL DEFAULT '',
    foreshadow_payoff   TEXT    NOT NULL DEFAULT '',
    setup_chapter_id    INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    payoff_chapter_id   INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    foreshadow_status   TEXT    NOT NULL DEFAULT 'pending',
    remark              TEXT    NOT NULL DEFAULT '',
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE documents (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id         INTEGER REFERENCES documents(id) ON DELETE CASCADE,
    sort_order        INTEGER NOT NULL DEFAULT 0,
    is_folder         INTEGER NOT NULL DEFAULT 0,
    document_title    TEXT    NOT NULL DEFAULT '',
    document_content  TEXT    NOT NULL DEFAULT '',
    created_at        INTEGER NOT NULL,
    updated_at        INTEGER NOT NULL
);
CREATE INDEX documents_parent ON documents(parent_id, sort_order);

CREATE TABLE revisions (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    chapter_id        INTEGER NOT NULL REFERENCES chapters(id) ON DELETE CASCADE,
    revision_title    TEXT    NOT NULL DEFAULT '',
    revision_content  TEXT    NOT NULL DEFAULT '',
    change_source     TEXT    NOT NULL DEFAULT 'manual',
    created_at        INTEGER NOT NULL
);
CREATE INDEX revisions_chapter ON revisions(chapter_id, created_at);

CREATE TABLE story_states (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    chapter_id     INTEGER REFERENCES chapters(id) ON DELETE SET NULL,
    state_summary  TEXT    NOT NULL DEFAULT '',
    state_payload  TEXT    NOT NULL DEFAULT '{}',
    created_at     INTEGER NOT NULL
);

CREATE TABLE sessions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    session_title   TEXT    NOT NULL DEFAULT '',
    session_mode    TEXT    NOT NULL DEFAULT 'chat',
    agent_id        INTEGER,
    model_id        INTEGER,
    session_config  TEXT    NOT NULL DEFAULT '{}',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE messages (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id          INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    message_role        TEXT    NOT NULL,
    message_kind        TEXT    NOT NULL DEFAULT 'text',
    speaker_name        TEXT,
    message_content     TEXT    NOT NULL DEFAULT '',
    reasoning_content   TEXT,
    message_tool_calls  TEXT    NOT NULL DEFAULT '[]',
    tool_call_id        TEXT,
    token_usage         TEXT,
    model_id            INTEGER,
    created_at          INTEGER NOT NULL
);
CREATE INDEX messages_session ON messages(session_id, id);

CREATE TABLE agent_rules (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    rule_name    TEXT    NOT NULL,
    rule_content TEXT    NOT NULL DEFAULT '',
    is_enabled   INTEGER NOT NULL DEFAULT 1,
    sort_order   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE skills (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    call_name          TEXT    NOT NULL UNIQUE,
    skill_name         TEXT    NOT NULL,
    when_to_use        TEXT    NOT NULL DEFAULT '',
    skill_description  TEXT    NOT NULL DEFAULT '',
    skill_category     TEXT    NOT NULL DEFAULT '',
    skill_body         TEXT    NOT NULL DEFAULT '',
    is_enabled         INTEGER NOT NULL DEFAULT 1,
    is_builtin         INTEGER NOT NULL DEFAULT 0,
    skill_version      INTEGER NOT NULL DEFAULT 1,
    is_revoked         INTEGER NOT NULL DEFAULT 0,
    skill_source       TEXT    NOT NULL DEFAULT '',
    created_at         INTEGER NOT NULL,
    updated_at         INTEGER NOT NULL
);

CREATE TABLE skill_references (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    skill_id           INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    reference_path     TEXT    NOT NULL,
    reference_kind     TEXT    NOT NULL DEFAULT 'markdown',
    reference_content  TEXT    NOT NULL DEFAULT '',
    reference_size     INTEGER NOT NULL DEFAULT 0,
    UNIQUE (skill_id, reference_path)
);

CREATE TABLE skill_revisions (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    skill_id        INTEGER NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    revision_kind   TEXT    NOT NULL DEFAULT 'baseline',
    revision_body   TEXT    NOT NULL DEFAULT '',
    revision_files  TEXT    NOT NULL DEFAULT '[]',
    created_at      INTEGER NOT NULL
);

CREATE TABLE memories (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    memory_scope        TEXT    NOT NULL DEFAULT 'work',
    memory_kind         TEXT    NOT NULL DEFAULT 'preference',
    memory_priority     TEXT    NOT NULL DEFAULT 'core',
    memory_content      TEXT    NOT NULL DEFAULT '',
    source_session_id   INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
    created_at          INTEGER NOT NULL,
    updated_at          INTEGER NOT NULL
);

CREATE TABLE tasks (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    task_title   TEXT    NOT NULL,
    task_status  TEXT    NOT NULL DEFAULT 'todo',
    task_source  TEXT    NOT NULL DEFAULT 'manual',
    created_at   INTEGER NOT NULL
);

CREATE TABLE tips (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    tip_content  TEXT    NOT NULL,
    created_at   INTEGER NOT NULL
);
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn run(connection: &rusqlite::Connection, migrations: &[(i64, &str)]) {
        for (_, sql) in migrations {
            connection.execute_batch(sql).unwrap();
        }
    }

    /// 两个库的全部表。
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

    /// 某张表的全部列。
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

    #[test]
    fn global_schema_creates_every_table() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        run(&connection, &[(1, GLOBAL_1)]);
        let tables = tables(&connection);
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
                tables.iter().any(|table_name| table_name == expected),
                "缺少表 {expected}：{tables:?}"
            );
        }
    }

    #[test]
    fn work_schema_creates_every_table() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        run(&connection, &[(1, WORK_1)]);
        let tables = tables(&connection);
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
                tables.iter().any(|table_name| table_name == expected),
                "缺少表 {expected}：{tables:?}"
            );
        }
    }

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

    #[test]
    fn a_skill_call_name_is_unique_within_a_work() {
        let connection = rusqlite::Connection::open_in_memory().unwrap();
        run(&connection, &[(1, WORK_1)]);
        let insert = "INSERT INTO skills (call_name, skill_name, created_at, updated_at) VALUES ('a', 'A', 0, 0)";
        connection.execute(insert, []).unwrap();
        assert!(connection.execute(insert, []).is_err());
    }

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
    }

    #[test]
    fn the_second_migration_adds_the_audit_columns_to_the_work_tables() {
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
}
