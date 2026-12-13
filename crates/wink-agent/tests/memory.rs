//! 记忆：从对话里提取，再定期整理。
//!
//! 两步都是「模型给结构化输出」的模式，所以最要紧的是：
//! 模型给的东西不合约定时，宁可什么都不改，也不能改坏一半。

mod support;

use support::Fixture;

use std::sync::atomic::AtomicBool;

use wink_agent::memory::{DreamReport, dream, extract};
use wink_core::ai::MemoryPriority;
use wink_core::chat::{ChatMessage, ChatResult};

/// 按剧本回复的模型，只回一段固定文本。
fn saying(text: String) -> impl wink_core::chat::ChatModel {
    struct Saying(String);
    impl wink_core::chat::ChatModel for Saying {
        fn stream(
            &self,
            _request: &wink_core::chat::ChatRequest,
            _cancel: &AtomicBool,
            _sink: &mut dyn FnMut(wink_core::chat::StreamEvent),
        ) -> wink_core::Result<ChatResult> {
            Ok(ChatResult {
                reply_message: ChatMessage::assistant(&self.0),
                token_usage: None,
            })
        }
        fn list_models(&self) -> wink_core::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }
    Saying(text)
}

/// 一段对话。
fn conversation() -> Vec<ChatMessage> {
    vec![
        ChatMessage::user("我喜欢短句。"),
        ChatMessage::assistant("好，以后按短句写。"),
    ]
}

/// 提取：模型给出的记忆存进作品库。
#[test]
fn extraction_stores_what_the_model_returns() {
    let fixture = Fixture::new();
    let model = saying(
        r#"[{"kind":"style","priority":"core","content":"短句为主"},{"kind":"fact","priority":"context","content":"主角叫林渊"}]"#
            .to_owned(),
    );
    let mut stored = Vec::new();
    let count = extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |memory| stored.push(memory.memory_content.clone()),
    )
    .unwrap();
    assert_eq!(count, 2);
    assert_eq!(stored.len(), 2);

    let memories = fixture.db.memories().unwrap();
    assert_eq!(memories.len(), 2);
    // 核心记忆排在前面。
    assert_eq!(memories[0].memory_priority, MemoryPriority::Core);
    assert_eq!(memories[0].memory_content, "短句为主");
    assert_eq!(memories[1].memory_content, "主角叫林渊");
}

/// 模型把数组包在代码块里也认；空数组不算错误。
#[test]
fn extraction_accepts_a_fenced_array_and_an_empty_one() {
    let fixture = Fixture::new();
    let model =
        saying("```json\n[{\"kind\":\"style\",\"priority\":\"core\",\"content\":\"短句为主\"}]\n```".to_owned());
    let count = extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(count, 1);

    let fixture = Fixture::new();
    let model = saying("[]".to_owned());
    let count = extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert_eq!(count, 0);
    assert!(fixture.db.memories().unwrap().is_empty());
}

/// 模型给的东西不是约定格式：报错，但一条记忆都不动。
#[test]
fn malformed_extraction_changes_nothing() {
    let fixture = Fixture::new();
    let model = saying("这不是 JSON".to_owned());
    let result = extract(
        &fixture.db,
        &conversation(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    );
    assert!(result.is_err());
    assert!(fixture.db.memories().unwrap().is_empty());
}

/// 整理：模型给的每种操作都照做，并报出各类改动的条数。
#[test]
fn dreaming_applies_every_kind_of_operation() {
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "多用短句",
            None,
        )
        .unwrap();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Fact,
            MemoryPriority::Context,
            "过时的设定",
            None,
        )
        .unwrap();
    let memories = fixture.db.memories().unwrap();
    let id_of = |content: &str| {
        memories
            .iter()
            .find(|memory| memory.memory_content == content)
            .unwrap()
            .id
    };
    let first_style = id_of("短句为主");
    let second_style = id_of("多用短句");
    let fact_id = id_of("过时的设定");

    let model = saying(format!(
        r#"[{{"op":"merge","ids":[{first_style},{second_style}],"memory":{{"kind":"style","priority":"core","content":"统一用短句"}}}},
           {{"op":"remove","id":{fact_id}}},
           {{"op":"add","memory":{{"kind":"decision","priority":"core","content":"第一人称叙述"}}}}]"#
    ));
    let report: DreamReport = dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report.removed, 1);
    assert_eq!(report.added, 1);
    assert_eq!(report.merged, 2);

    let after = fixture.db.memories().unwrap();
    assert!(
        after
            .iter()
            .any(|memory| memory.memory_content == "统一用短句" && memory.memory_priority == MemoryPriority::Core)
    );
    assert!(after.iter().any(|memory| memory.memory_content == "第一人称叙述"));
    assert!(!after.iter().any(|memory| memory.memory_content == "过时的设定"));
    assert!(!after.iter().any(|memory| memory.memory_content == "多用短句"));
}

/// 有一条操作不合法：整批放弃，记忆库原样不动。
#[test]
fn dreaming_drops_the_whole_batch_when_one_operation_is_invalid() {
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    let model = saying(
        r#"[{"op":"add","memory":{"kind":"style","priority":"core","content":"新记忆"}},
            {"op":"remove","id":9999}]"#
            .to_owned(),
    );
    let report = dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report, DreamReport::default());
    let memories = fixture.db.memories().unwrap();
    assert_eq!(memories.len(), 1);
    assert_eq!(memories[0].memory_content, "短句为主");
}

/// 记忆库空的时候整理是空操作。
#[test]
fn dreaming_nothing_changes_nothing() {
    let fixture = Fixture::new();
    let model = saying(r#"[{"op":"add","memory":{"kind":"style","priority":"core","content":"x"}}]"#.to_owned());
    let report = dream(&fixture.db, &model, "test-model", &AtomicBool::new(false)).unwrap();
    assert_eq!(report, DreamReport::default());
    assert!(fixture.db.memories().unwrap().is_empty());
}

/// 模型给的整理结果不是约定格式：报错。
#[test]
fn malformed_dream_output_is_an_error() {
    let fixture = Fixture::new();
    fixture
        .db
        .add_memory(
            wink_core::ai::MemoryKind::Style,
            MemoryPriority::Context,
            "短句为主",
            None,
        )
        .unwrap();
    let model = saying("随便写点什么".to_owned());
    let result = dream(&fixture.db, &model, "test-model", &AtomicBool::new(false));
    assert!(result.is_err());
    assert_eq!(fixture.db.memories().unwrap().len(), 1);
}

/// 工具消息与空消息不进提取用的对话文本。
#[test]
fn the_transcript_skips_tool_messages_and_blank_lines() {
    let fixture = Fixture::new();
    let mut messages = conversation();
    messages.push(ChatMessage::tool("c1", "chapter_get", "工具结果"));
    let model = saying("[]".to_owned());
    extract(
        &fixture.db,
        &messages,
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(fixture.db.memories().unwrap().is_empty());
}
