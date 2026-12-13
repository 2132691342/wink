//! AI 会话与消息。

use rusqlite::{OptionalExtension, params};
use wink_core::ai::{Message, MessageKind, Session, SessionMode};
use wink_core::{Id, now_ms};

use super::WorkDb;
use crate::{Error, Result, conv, enum_from, enum_text, from_json, json_value, to_json};

impl WorkDb {
    /// 全部会话，最近活跃的在前。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn sessions(&self) -> Result<Vec<Session>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM sessions ORDER BY updated_at DESC, id DESC")?;
        let work_id = self.work_id;
        let rows = statement
            .query_map([], |row| read_session(row, work_id))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// 会话 `id`。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn session(&self, id: Id) -> Result<Option<Session>> {
        let mut statement = self.connection.prepare("SELECT * FROM sessions WHERE id = ?1")?;
        let work_id = self.work_id;
        let session = statement
            .query_row(params![id], |row| read_session(row, work_id))
            .optional()?;
        Ok(session)
    }

    /// 新建会话并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn create_session(
        &self,
        session_title: &str,
        session_mode: SessionMode,
        agent_id: Option<Id>,
        model_id: Option<Id>,
    ) -> Result<Session> {
        let now = now_ms();
        self.connection.execute(
            "INSERT INTO sessions (session_title, session_mode, agent_id, model_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![session_title.trim(), enum_text(&session_mode), agent_id, model_id, now],
        )?;
        let id = self.connection.last_insert_rowid();
        self.session(id)?
            .ok_or_else(|| Error::Data(format!("会话 {id} 创建后读不到")))
    }

    /// 保存会话的标题、模型与会话配置。
    /// # Errors
    /// 数据库错误。
    pub fn update_session(&self, session: &Session) -> Result<()> {
        self.connection.execute(
            "UPDATE sessions SET session_title = ?2, session_mode = ?3, agent_id = ?4, model_id = ?5,
                    session_config = ?6, updated_at = ?7 WHERE id = ?1",
            params![
                session.id,
                session.session_title.trim(),
                enum_text(&session.session_mode),
                session.agent_id,
                session.model_id,
                to_json(&session.session_config),
                now_ms(),
            ],
        )?;
        Ok(())
    }

    /// 删除会话（消息一并删除）。
    /// # Errors
    /// 数据库错误。
    pub fn delete_session(&self, id: Id) -> Result<()> {
        self.connection
            .execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// 追加一条消息并返回它。
    /// # Errors
    /// 数据库错误。
    pub fn add_message(&self, message: &Message) -> Result<Message> {
        let now = now_ms();
        self.connection.execute(
            "INSERT INTO messages (session_id, message_role, message_kind, speaker_name, message_content,
                    reasoning_content, message_tool_calls, tool_call_id, token_usage, model_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                message.session_id,
                message.message_role,
                message.message_kind.key(),
                message.speaker_name,
                message.message_content,
                message.reasoning_content,
                message.message_tool_calls,
                message.tool_call_id,
                message.token_usage.map(|usage| to_json(&usage)),
                message.model_id,
                now,
            ],
        )?;
        let id = self.connection.last_insert_rowid();
        self.connection.execute(
            "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
            params![message.session_id, now],
        )?;
        Ok(Message {
            id,
            created_at: now,
            ..message.clone()
        })
    }

    /// 会话 `session_id` 的全部消息，按时间顺序。
    /// # Errors
    /// 数据库错误，或某行的列无法解析。
    pub fn messages(&self, session_id: Id) -> Result<Vec<Message>> {
        let mut statement = self
            .connection
            .prepare("SELECT * FROM messages WHERE session_id = ?1 ORDER BY id")?;
        let rows = statement
            .query_map(params![session_id], read_message)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

fn read_session(row: &rusqlite::Row<'_>, work_id: Id) -> rusqlite::Result<Session> {
    Ok(Session {
        id: row.get("id")?,
        work_id: Some(work_id),
        session_title: row.get("session_title")?,
        session_mode: enum_from("session_mode", &row.get::<_, String>("session_mode")?)?,
        agent_id: row.get("agent_id")?,
        model_id: row.get("model_id")?,
        session_config: json_value("session_config", row.get("session_config")?).map_err(conv)?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn read_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
    let kind_text: String = row.get("message_kind")?;
    Ok(Message {
        id: row.get("id")?,
        session_id: row.get("session_id")?,
        message_role: row.get("message_role")?,
        message_kind: MessageKind::from_key(&kind_text)
            .ok_or_else(|| conv(Error::Data(format!("列 message_kind 的值 {kind_text:?} 无法识别"))))?,
        speaker_name: row.get("speaker_name")?,
        message_content: row.get("message_content")?,
        reasoning_content: row.get("reasoning_content")?,
        message_tool_calls: row.get("message_tool_calls")?,
        tool_call_id: row.get("tool_call_id")?,
        token_usage: from_json("token_usage", row.get("token_usage")?)?,
        model_id: row.get("model_id")?,
        created_at: row.get("created_at")?,
    })
}
