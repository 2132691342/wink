//! 记忆：从对话里提取，存进作品库，再定期整理。[`extract`] 抽出值得长期记住的内容，[`dream`] 合并重复、升级重要、移除过时。
//! 两者的模型调用都带固定的结构化输出约定；解析失败时不改动任何记忆。

use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use wink_core::Id;
use wink_core::ai::{Memory, MemoryKind, MemoryPriority};
use wink_core::chat::{ChatMessage, ChatModel, ChatRequest};
use wink_store::WorkDb;

use crate::{Error, Result};

/// 一条待存的记忆。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewMemory {
    /// 分类。
    #[serde(rename = "kind")]
    pub memory_kind: MemoryKind,
    /// 优先级。
    #[serde(rename = "priority")]
    pub memory_priority: MemoryPriority,
    /// 内容：具体、可复用的一句话。
    #[serde(rename = "content")]
    pub memory_content: String,
}

/// 整理时的一项操作。字段名是与模型约定的线上格式。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DreamOp {
    /// 新增一条记忆。
    Add {
        /// 要新增的记忆。
        #[serde(rename = "memory")]
        new_memory: NewMemory,
    },
    /// 合并多条记忆为一条。
    Merge {
        /// 被合并的记忆标识。
        #[serde(rename = "ids")]
        memory_ids: Vec<Id>,
        /// 合并后的记忆。
        #[serde(rename = "memory")]
        new_memory: NewMemory,
    },
    /// 修改一条记忆的分类、优先级或内容。
    Update {
        /// 记忆标识。
        #[serde(rename = "id")]
        memory_id: Id,
        /// 修改后的记忆。
        #[serde(rename = "memory")]
        new_memory: NewMemory,
    },
    /// 移除一条过时的记忆。
    Remove {
        /// 记忆标识。
        #[serde(rename = "id")]
        memory_id: Id,
    },
}

/// 整理的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DreamReport {
    /// 新增条数。
    pub added: usize,
    /// 合并后消失的条数。
    pub merged: usize,
    /// 修改条数。
    pub updated: usize,
    /// 移除条数。
    pub removed: usize,
}

/// 提取记忆的系统提示。
pub fn extract_prompt() -> &'static str {
    "你是写作助手的记忆管理员。下面是一段对话记录。请抽出值得长期记住的内容：\n\
     - preference：用户的写作偏好（人称、节奏、题材偏好、讨厌的写法）\n\
     - decision：用户已经做出的决定（剧情走向、人物命运、设定取舍）\n\
     - style：用户认可或要求的文风\n\
     - world：世界观里已经确定的事实\n\
     - character：人物设定里已经确定的事实\n\
     - fact：其他以后还用得上的事实\n\
     只抽用户明确说过或明确同意的内容，不要推测，不要记录一次性的闲聊。\n\
     每条内容写成具体的一句话，脱离对话也能看懂。\n\
     重要的用 core，其余用 context。\n\n\
     只输出一个 JSON 数组，不要任何其他文字。数组的每一项形如：\n\
     {\"kind\":\"preference\",\"priority\":\"core\",\"content\":\"……\"}\n\
     没有值得记的就输出 []。"
}

/// 整理记忆的系统提示。
pub fn dream_prompt() -> &'static str {
    "你是写作助手的记忆管理员。下面是当前的全部记忆（每条带标识）。请整理它们：\n\
     - 合并内容重复或高度相似的记忆（merge）\n\
     - 把重要且以后每次写作都用得上的升级为 core，其余降为 context（update）\n\
     - 移除已经过时、被后续决定推翻或不再有用的记忆（remove）\n\
     - 把零散的记忆归纳成更完整的一条（add）\n\
     不要凭空新增没有依据的内容；拿不准的保持原样。\n\n\
     只输出一个 JSON 数组，不要任何其他文字。数组的每一项是下面之一：\n\
     {\"op\":\"merge\",\"ids\":[1,2],\"memory\":{\"kind\":\"fact\",\"priority\":\"core\",\"content\":\"……\"}}\n\
     {\"op\":\"update\",\"id\":3,\"memory\":{\"kind\":\"style\",\"priority\":\"context\",\"content\":\"……\"}}\n\
     {\"op\":\"remove\",\"id\":4}\n\
     {\"op\":\"add\",\"memory\":{\"kind\":\"decision\",\"priority\":\"core\",\"content\":\"……\"}}\n\
     不需要改动就输出 []。"
}

/// 从 `messages` 里提取记忆并存入作品库。返回新增的记忆条数。`on_stored` 在每存下一条时被调用。
/// # Errors
/// 模型调用失败，或返回的内容无法解析成约定的格式。
pub fn extract(
    db: &WorkDb,
    messages: &[ChatMessage],
    model: &dyn ChatModel,
    model_name: &str,
    session_id: Option<Id>,
    cancel: &AtomicBool,
    mut on_stored: impl FnMut(&NewMemory),
) -> Result<usize> {
    if messages.is_empty() {
        return Ok(0);
    }
    let transcript = render(messages);
    let request = ChatRequest::new(model_name, vec![ChatMessage::user(transcript)]).system_prompt(extract_prompt());
    let result = model.stream(&request, cancel, &mut |_| {})?;
    let items = parse_memories(&result.reply_message.message_content)?;
    let mut stored = 0;
    for item in items {
        if db
            .add_memory(item.memory_kind, item.memory_priority, &item.memory_content, session_id)?
            .is_some()
        {
            on_stored(&item);
            stored += 1;
        }
    }
    Ok(stored)
}

/// 整理作品库里的记忆，返回各项改动的条数。模型给出的操作先全部校验再执行，有一项不合法就整批放弃。
/// # Errors
/// 模型调用失败，或返回的内容无法解析成约定的格式。
pub fn dream(db: &WorkDb, model: &dyn ChatModel, model_name: &str, cancel: &AtomicBool) -> Result<DreamReport> {
    let memories = db.memories()?;
    if memories.is_empty() {
        return Ok(DreamReport::default());
    }
    let mut listing = String::from("当前记忆：\n");
    for memory in &memories {
        listing.push_str(&format!(
            "- [{}] ({}) {} {}\n",
            memory.id,
            memory.memory_priority.label(),
            memory.memory_kind.label(),
            memory.memory_content
        ));
    }
    let request = ChatRequest::new(model_name, vec![ChatMessage::user(listing)]).system_prompt(dream_prompt());
    let result = model.stream(&request, cancel, &mut |_| {})?;
    let ops = parse_ops(&result.reply_message.message_content)?;
    let valid = ops.iter().all(|op| validate(db, op));
    if !valid {
        return Ok(DreamReport::default());
    }
    let mut report = DreamReport::default();
    for op in ops {
        match op {
            DreamOp::Add { new_memory } => {
                if db
                    .add_memory(
                        new_memory.memory_kind,
                        new_memory.memory_priority,
                        &new_memory.memory_content,
                        None,
                    )?
                    .is_some()
                {
                    report.added += 1;
                }
            }
            DreamOp::Merge { memory_ids, new_memory } => {
                for memory_id in &memory_ids {
                    db.delete_memory(*memory_id)?;
                }
                db.add_memory(
                    new_memory.memory_kind,
                    new_memory.memory_priority,
                    &new_memory.memory_content,
                    None,
                )?;
                report.merged += memory_ids.len();
            }
            DreamOp::Update { memory_id, new_memory } => {
                db.update_memory(&Memory {
                    id: memory_id,
                    memory_scope: wink_core::ai::Scope::Work,
                    work_id: Some(db.work_id()),
                    memory_kind: new_memory.memory_kind,
                    memory_priority: new_memory.memory_priority,
                    memory_content: new_memory.memory_content,
                    source_session_id: None,
                    created_at: 0,
                    created_by: String::new(),
                    updated_at: 0,
                    updated_by: String::new(),
                    deleted_at: None,
                    remark: String::new(),
                })?;
                report.updated += 1;
            }
            DreamOp::Remove { memory_id } => {
                db.delete_memory(memory_id)?;
                report.removed += 1;
            }
        }
    }
    Ok(report)
}

/// 把对话渲染成给模型看的文本。
fn render(messages: &[ChatMessage]) -> String {
    let mut out = String::from("对话记录：\n");
    for message in messages {
        let who = match message.message_role {
            wink_core::chat::ChatRole::User => "用户",
            wink_core::chat::ChatRole::Assistant => "助手",
            // 工具结果与注入的系统提示不是对话本身，不参与提取。
            wink_core::chat::ChatRole::Tool | wink_core::chat::ChatRole::System => continue,
        };
        let content = message.message_content.trim();
        if content.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{who}：{content}\n"));
    }
    out
}

/// 取出模型回复里的 JSON 数组（允许模型把 JSON 包在代码块里，或前后带一句说明）。
fn json_array(text: &str) -> Result<serde_json::Value> {
    let trimmed = text.trim();
    let candidate = match trimmed.find("```") {
        Some(open) => {
            let rest = &trimmed[open + 3..];
            let rest = rest.split_once('\n').map_or(rest, |(_, rest)| rest);
            rest.split("```").next().unwrap_or(rest).trim()
        }
        None => {
            let start = trimmed
                .find('[')
                .ok_or_else(|| Error::Format("没有找到 JSON 数组".to_owned()))?;
            let end = trimmed
                .rfind(']')
                .ok_or_else(|| Error::Format("没有找到 JSON 数组".to_owned()))?;
            &trimmed[start..=end]
        }
    };
    serde_json::from_str(candidate)
        .map_err(|error| Error::Format(format!("{error}：{}", crate::builtin::truncate(candidate, 200))))
}

fn parse_memories(text: &str) -> Result<Vec<NewMemory>> {
    let value = json_array(text)?;
    serde_json::from_value(value).map_err(|error| Error::Format(format!("记忆数组的格式不对：{error}")))
}

fn parse_ops(text: &str) -> Result<Vec<DreamOp>> {
    let value = json_array(text)?;
    serde_json::from_value(value).map_err(|error| Error::Format(format!("整理操作的格式不对：{error}")))
}

/// 一项操作是否可以执行。
fn validate(db: &WorkDb, op: &DreamOp) -> bool {
    let exists = |memory_id: &Id| {
        db.memories()
            .is_ok_and(|memories| memories.iter().any(|memory| memory.id == *memory_id))
    };
    let filled = |new_memory: &NewMemory| !new_memory.memory_content.trim().is_empty();
    match op {
        DreamOp::Add { new_memory } => filled(new_memory),
        DreamOp::Merge { memory_ids, new_memory } => {
            memory_ids.len() >= 2 && filled(new_memory) && memory_ids.iter().all(exists)
        }
        DreamOp::Update { memory_id, new_memory } => filled(new_memory) && exists(memory_id),
        DreamOp::Remove { memory_id } => exists(memory_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use wink_core::chat::{ChatResult, StreamEvent};
    use wink_store::{Paths, Store};

    struct Fixed(String);

    impl ChatModel for Fixed {
        fn stream(
            &self,
            _request: &ChatRequest,
            _cancel: &AtomicBool,
            _sink: &mut dyn FnMut(StreamEvent),
        ) -> wink_core::Result<ChatResult> {
            Ok(ChatResult {
                reply_message: ChatMessage::assistant(self.0.clone()),
                token_usage: None,
            })
        }

        fn list_models(&self) -> wink_core::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }

    struct Fixture {
        db: WorkDb,
        root: std::path::PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn fixture() -> Fixture {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-memory-test-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        Fixture { db, root }
    }

    fn conversation() -> Vec<ChatMessage> {
        vec![
            ChatMessage::user("以后都用第一人称写。"),
            ChatMessage::assistant("好的，记住了。"),
            ChatMessage::user("主角最后会死。"),
        ]
    }

    #[test]
    fn extraction_stores_what_the_model_returns() {
        let fixture = fixture();
        let reply = r#"[{"kind":"preference","priority":"core","content":"用户要求用第一人称写作。"},
                       {"kind":"decision","priority":"core","content":"主角的结局是死亡。"}]"#;
        let stored = Mutex::new(Vec::new());
        let count = extract(
            &fixture.db,
            &conversation(),
            &Fixed(reply.to_owned()),
            "m",
            Some(7),
            &AtomicBool::new(false),
            |memory| stored.lock().unwrap().push(memory.clone()),
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(stored.lock().unwrap().len(), 2);
        let memories = fixture.db.memories().unwrap();
        assert_eq!(memories.len(), 2);
        assert!(
            memories
                .iter()
                .any(|memory| memory.memory_content == "用户要求用第一人称写作。"
                    && memory.memory_kind == MemoryKind::Preference)
        );
        // 测试里没有创建会话 7：来源不存在时留空，而不是拒绝这条记忆。
        assert!(memories.iter().all(|memory| memory.source_session_id.is_none()));
    }

    #[test]
    fn extraction_skips_duplicates_and_empty_content() {
        let fixture = fixture();
        let reply = r#"[{"kind":"preference","priority":"core","content":"用户要求用第一人称写作。"},
                       {"kind":"preference","priority":"core","content":"用户要求用第一人称写作。"},
                       {"kind":"fact","priority":"context","content":"  "}]"#;
        let count = extract(
            &fixture.db,
            &conversation(),
            &Fixed(reply.to_owned()),
            "m",
            None,
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(fixture.db.memories().unwrap().len(), 1);
    }

    #[test]
    fn extraction_accepts_a_fenced_array_and_an_empty_one() {
        let fixture = fixture();
        let reply =
            "好的，这是结果：\n```json\n[{\"kind\":\"style\",\"priority\":\"context\",\"content\":\"短句。\"}]\n```\n";
        assert_eq!(
            extract(
                &fixture.db,
                &conversation(),
                &Fixed(reply.to_owned()),
                "m",
                None,
                &AtomicBool::new(false),
                |_| {}
            )
            .unwrap(),
            1
        );
        assert_eq!(
            extract(
                &fixture.db,
                &conversation(),
                &Fixed("[]".to_owned()),
                "m",
                None,
                &AtomicBool::new(false),
                |_| {}
            )
            .unwrap(),
            0
        );
        assert_eq!(
            extract(
                &fixture.db,
                &[],
                &Fixed("[]".to_owned()),
                "m",
                None,
                &AtomicBool::new(false),
                |_| {}
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn malformed_extraction_changes_nothing() {
        let fixture = fixture();
        for reply in [
            "这不是 JSON",
            "[{\"kind\":\"mood\"}]",
            "[{\"kind\":\"fact\"}]",
            "{\"kind\":\"fact\"}",
        ] {
            let result = extract(
                &fixture.db,
                &conversation(),
                &Fixed(reply.to_owned()),
                "m",
                None,
                &AtomicBool::new(false),
                |_| {},
            );
            assert!(matches!(result, Err(Error::Format(_))), "{reply}: {result:?}");
        }
        assert!(fixture.db.memories().unwrap().is_empty());
    }

    #[test]
    fn dreaming_applies_every_kind_of_operation() {
        let fixture = fixture();
        let a = fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Context, "林渊是左撇子", None)
            .unwrap()
            .unwrap();
        let b = fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Context, "主角惯用左手", None)
            .unwrap()
            .unwrap();
        let c = fixture
            .db
            .add_memory(MemoryKind::Style, MemoryPriority::Context, "短句", None)
            .unwrap()
            .unwrap();
        let d = fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Core, "过时的设定", None)
            .unwrap()
            .unwrap();

        let reply = format!(
            r#"[
                {{"op":"merge","ids":[{a},{b}],"memory":{{"kind":"fact","priority":"core","content":"林渊是左撇子，惯用左手。"}}}},
                {{"op":"update","id":{c},"memory":{{"kind":"style","priority":"core","content":"文风以短句为主。"}}}},
                {{"op":"remove","id":{d}}},
                {{"op":"add","memory":{{"kind":"decision","priority":"core","content":"结局是悲剧。"}}}}
            ]"#
        );
        let report = dream(&fixture.db, &Fixed(reply), "m", &AtomicBool::new(false)).unwrap();
        assert_eq!(
            report,
            DreamReport {
                added: 1,
                merged: 2,
                updated: 1,
                removed: 1
            }
        );
        let memories = fixture.db.memories().unwrap();
        assert_eq!(memories.len(), 3);
        assert!(
            memories
                .iter()
                .any(|memory| memory.memory_content == "林渊是左撇子，惯用左手。"
                    && memory.memory_priority == MemoryPriority::Core)
        );
        assert!(
            memories
                .iter()
                .any(|memory| memory.memory_content == "文风以短句为主。")
        );
        assert!(memories.iter().any(|memory| memory.memory_content == "结局是悲剧。"));
        assert!(!memories.iter().any(|memory| memory.memory_content == "过时的设定"));
    }

    #[test]
    fn dreaming_nothing_or_an_empty_list_changes_nothing() {
        let fixture = fixture();
        assert_eq!(
            dream(&fixture.db, &Fixed("[]".to_owned()), "m", &AtomicBool::new(false)).unwrap(),
            DreamReport::default()
        );
        fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Core, "x", None)
            .unwrap();
        assert_eq!(
            dream(&fixture.db, &Fixed("[]".to_owned()), "m", &AtomicBool::new(false)).unwrap(),
            DreamReport::default()
        );
        assert_eq!(fixture.db.memories().unwrap().len(), 1);
    }

    #[test]
    fn a_batch_with_an_invalid_operation_is_dropped_whole() {
        let fixture = fixture();
        let a = fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Core, "甲", None)
            .unwrap()
            .unwrap();
        let reply = format!(
            r#"[{{"op":"remove","id":{a}}},{{"op":"remove","id":9999}},{{"op":"merge","ids":[{a}],"memory":{{"kind":"fact","priority":"core","content":"乙"}}}}]"#
        );
        let report = dream(&fixture.db, &Fixed(reply), "m", &AtomicBool::new(false)).unwrap();
        assert_eq!(report, DreamReport::default());
        assert_eq!(fixture.db.memories().unwrap().len(), 1);
    }

    #[test]
    fn malformed_dream_output_is_an_error() {
        let fixture = fixture();
        fixture
            .db
            .add_memory(MemoryKind::Fact, MemoryPriority::Core, "甲", None)
            .unwrap();
        for reply in ["随便说说", "[{\"op\":\"explode\"}]", "[{\"op\":\"remove\"}]"] {
            let result = dream(&fixture.db, &Fixed(reply.to_owned()), "m", &AtomicBool::new(false));
            assert!(matches!(result, Err(Error::Format(_))), "{reply}: {result:?}");
        }
        assert_eq!(fixture.db.memories().unwrap().len(), 1);
    }

    #[test]
    fn the_transcript_skips_tool_messages_and_blank_lines() {
        let messages = vec![
            ChatMessage::user("第一句"),
            ChatMessage::tool("c1", "chapter_get", "工具结果不参与"),
            ChatMessage::assistant("   "),
            ChatMessage::system("系统提示不参与"),
            ChatMessage::assistant("第二句"),
        ];
        let text = render(&messages);
        assert!(text.contains("用户：第一句"));
        assert!(text.contains("助手：第二句"));
        assert!(!text.contains("工具结果"));
        assert!(!text.contains("系统提示"));
    }

    #[test]
    fn prompts_state_the_output_contract() {
        assert!(extract_prompt().contains("JSON 数组"));
        assert!(extract_prompt().contains("preference"));
        assert!(dream_prompt().contains("merge"));
        assert!(dream_prompt().contains("remove"));
    }
}
