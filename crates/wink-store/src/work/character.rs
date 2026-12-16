//! 人物档案。

use rusqlite::{OptionalExtension, params};
use wink_core::model::Character;
use wink_core::{Id, now_ms};

use super::WorkDb;
use crate::{Error, Result, conv, from_json_or_default, json_list, json_text, path_from, path_text, to_json};

impl WorkDb {
    /// 全部人物，按姓名。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn characters(&self) -> Result<Vec<Character>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM characters WHERE deleted_at IS NULL ORDER BY character_name, id")?;
        let rows = statement
            .query_map([], read_character)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 人物 `id`；已删除的人物读不到。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn character(&self, id: Id) -> Result<Option<Character>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM characters WHERE id = ?1 AND deleted_at IS NULL")?;
        let character = statement.query_row(params![id], read_character).optional()?;
        Ok(character)
    }

    /// 新建人物并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_character(&self, character_name: &str) -> Result<Character> {
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        self.connection.execute(
            "INSERT INTO characters (character_name, created_at, created_by, updated_at, updated_by)
             VALUES (?1, ?2, ?3, ?2, ?3)",
            params![character_name.trim(), now, actor],
        )?;
        let id = self.connection.last_insert_rowid();
        self.character(id)?
            .ok_or_else(|| Error::Data(format!("人物 {id} 创建后读不到")))
    }

    /// 保存人物档案。
    /// # Errors
    /// 数据库错误，或人物不存在。
    pub fn update_character(&self, character: &Character) -> Result<()> {
        let updated = self.connection.execute(
            "UPDATE characters SET character_name = ?2, character_role = ?3, character_gender = ?4, character_identity = ?5,
                    character_age = ?6, character_motive = ?7, character_arc = ?8, character_appearance = ?9,
                    character_biography = ?10, character_speech = ?11, character_personality = ?12,
                    character_behavior_tags = ?13, current_location = ?14, current_injuries = ?15,
                    current_possessions = ?16, current_abilities = ?17, current_emotion = ?18, current_goal = ?19,
                    public_identity = ?20, knowledge_boundary = ?21, character_aliases = ?22, character_groups = ?23,
                    first_chapter_id = ?24, avatar_path = ?25, updated_at = ?26, updated_by = ?27, remark = ?28
             WHERE id = ?1",
            params![
                character.id,
                character.character_name.trim(),
                character.character_role,
                character.character_gender,
                character.character_identity,
                character.character_age,
                character.character_motive,
                character.character_arc,
                character.character_appearance,
                character.character_biography,
                character.character_speech,
                character.character_personality,
                to_json(&character.character_behavior_tags),
                character.current_location,
                character.current_injuries,
                character.current_possessions,
                character.current_abilities,
                character.current_emotion,
                character.current_goal,
                character.public_identity,
                character.knowledge_boundary,
                json_text(&character.character_aliases),
                json_text(&character.character_groups),
                character.first_chapter_id,
                path_text(character.avatar_path.as_deref()),
                now_ms(),
                crate::actor_or_user(&character.updated_by),
                character.remark,
            ],
        )?;
        if updated == 0 {
            return Err(Error::Data(format!("人物 {} 不存在", character.id)));
        }
        Ok(())
    }

    /// 删除人物：软删除，指向它的关系一并软删除。
    /// # Errors
    /// 数据库错误。
    pub fn delete_character(&self, id: Id) -> Result<()> {
        let transaction = self.connection.unchecked_transaction()?;
        let now = now_ms();
        let actor = wink_core::Actor::User.label();
        transaction.execute(
            "UPDATE relations SET deleted_at = ?2, updated_at = ?2, updated_by = ?3
             WHERE deleted_at IS NULL AND ((source_kind = 'character' AND source_id = ?1)
                    OR (target_kind = 'character' AND target_id = ?1))",
            params![id, now, actor],
        )?;
        transaction.execute(
            "UPDATE characters SET deleted_at = ?2, updated_at = ?2, updated_by = ?3 WHERE id = ?1",
            params![id, now, actor],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

fn read_character(row: &rusqlite::Row<'_>) -> rusqlite::Result<Character> {
    let audit = crate::Audit::read(row)?;
    Ok(Character {
        id: row.get("id")?,
        character_name: row.get("character_name")?,
        character_role: row.get("character_role")?,
        character_gender: row.get("character_gender")?,
        character_identity: row.get("character_identity")?,
        character_age: row.get("character_age")?,
        character_motive: row.get("character_motive")?,
        character_arc: row.get("character_arc")?,
        character_appearance: row.get("character_appearance")?,
        character_biography: row.get("character_biography")?,
        character_speech: row.get("character_speech")?,
        character_personality: row.get("character_personality")?,
        character_behavior_tags: from_json_or_default("character_behavior_tags", row.get("character_behavior_tags")?)?,
        current_location: row.get("current_location")?,
        current_injuries: row.get("current_injuries")?,
        current_possessions: row.get("current_possessions")?,
        current_abilities: row.get("current_abilities")?,
        current_emotion: row.get("current_emotion")?,
        current_goal: row.get("current_goal")?,
        public_identity: row.get("public_identity")?,
        knowledge_boundary: row.get("knowledge_boundary")?,
        character_aliases: json_list("character_aliases", row.get("character_aliases")?).map_err(conv)?,
        character_groups: json_list("character_groups", row.get("character_groups")?).map_err(conv)?,
        first_chapter_id: row.get("first_chapter_id")?,
        avatar_path: path_from(row.get("avatar_path")?),
        created_at: row.get("created_at")?,
        created_by: audit.created_by,
        updated_at: row.get("updated_at")?,
        updated_by: audit.updated_by,
        deleted_at: audit.deleted_at,
        remark: audit.remark,
    })
}
