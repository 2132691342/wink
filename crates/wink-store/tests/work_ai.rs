//! 作品库的智能体侧数据：版本历史、故事状态、会话与消息、规则、记忆、待办、技能。

mod support;

use support::TempWork;

use wink_core::ai::{
    AgentRule, Memory, MemoryKind, MemoryPriority, Message, MessageKind, ReferenceKind, Scope, SessionMode, Skill,
    SkillReference, SkillRevisionKind,
};
use wink_core::model::{ChangeSource, ChapterKind, TaskSource, TaskStatus};

fn sample_skill(call_name: &str, body: &str) -> Skill {
    Skill {
        id: 0,
        call_name: call_name.to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: "写正文时".to_owned(),
        skill_description: "写作规则".to_owned(),
        skill_category: "结构".to_owned(),
        skill_body: body.to_owned(),
        skill_references: vec![SkillReference {
            id: 0,
            skill_id: 0,
            reference_path: "density.md".to_owned(),
            reference_kind: ReferenceKind::Markdown,
            reference_content: "300 字一个爽点".to_owned(),
            reference_size: 0,
        }],
        is_enabled: true,
        is_builtin: false,
        skill_version: 1,
        is_revoked: false,
        skill_source: "builtin".to_owned(),
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    }
}

/// 版本历史：最新在前，裁剪时至少留一条，回滚本身也留快照。
///
/// 「回滚也能再回滚」靠的是回滚前先把当前内容存一份。
#[test]
fn revisions_are_newest_first_and_pruned() {
    let db = TempWork::new("revision");
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "第一章", None).unwrap();
    db.add_revision(chapter.id, "第一章", "初稿", ChangeSource::Manual)
        .unwrap();
    db.add_revision(chapter.id, "第一章", "AI 版", ChangeSource::Ai)
        .unwrap();
    db.add_revision(chapter.id, "第一章", "定稿", ChangeSource::Rollback)
        .unwrap();
    let revisions = db.revisions(chapter.id).unwrap();
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[0].revision_content, "定稿");
    assert_eq!(revisions[0].change_source, ChangeSource::Rollback);
    assert_eq!(db.revision(revisions[0].id).unwrap().unwrap().revision_content, "定稿");
    assert_eq!(db.prune_revisions(chapter.id, 2).unwrap(), 1);
    assert_eq!(db.revisions(chapter.id).unwrap().len(), 2);
    // 章节删了，历史跟着看不见。
    db.delete_chapter(chapter.id).unwrap();
    assert!(db.revisions(chapter.id).unwrap().is_empty());
}

/// 故事状态只追加，取最近几份。
#[test]
fn story_states_keep_the_latest_snapshots() {
    let db = TempWork::new("story");
    for i in 0..5 {
        db.add_story_state(None, &format!("第 {i} 份"), &serde_json::json!({ "i": i }))
            .unwrap();
    }
    let states = db.story_states(2).unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(states[0].state_summary, "第 4 份");
    assert_eq!(states[0].state_payload["i"], 4);
}

/// 会话与消息：消息带角色、说话人、用量与工具调用。
#[test]
fn sessions_and_messages_round_trip() {
    let db = TempWork::new("session");
    let session = db.create_session("  构思  ", SessionMode::Theater, None, None).unwrap();
    assert_eq!(session.session_title, "构思");
    assert_eq!(session.session_mode, SessionMode::Theater);
    assert_eq!(session.work_id, Some(db.work_id()));
    let mut edited = session.clone();
    edited.session_config = serde_json::json!({ "rounds": 3 });
    db.update_session(&edited).unwrap();
    assert_eq!(db.session(session.id).unwrap().unwrap().session_config["rounds"], 3);
    assert_eq!(db.sessions().unwrap()[0].work_id, Some(db.work_id()));

    let message = Message {
        id: 0,
        session_id: session.id,
        message_role: "assistant".to_owned(),
        message_kind: MessageKind::Text,
        speaker_name: Some("林渊".to_owned()),
        message_content: "三幕结构".to_owned(),
        reasoning_content: Some("先想结构".to_owned()),
        message_tool_calls: "[]".to_owned(),
        tool_call_id: None,
        token_usage: Some(wink_core::chat::Usage {
            input_tokens: 10,
            output_tokens: 20,
            ..Default::default()
        }),
        model_id: None,
        created_at: 0,
    };
    db.add_message(&message).unwrap();
    db.add_message(&Message {
        message_content: "好".to_owned(),
        message_role: "user".to_owned(),
        token_usage: None,
        ..message.clone()
    })
    .unwrap();
    let messages = db.messages(session.id).unwrap();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0].speaker_name.as_deref(), Some("林渊"));
    assert_eq!(messages[0].token_usage.unwrap().output_tokens, 20);
    assert_eq!(messages[1].message_content, "好");
    assert_eq!(messages[1].message_kind, MessageKind::Text);
    assert!(messages[0].id < messages[1].id);

    db.delete_session(session.id).unwrap();
    assert!(db.messages(session.id).unwrap().is_empty());
}

/// 规则、记忆、待办、灵感：四种挂在作品上的东西。
///
/// 记忆的语义最特别：内容重复不算新增，来源会话没了也不拒绝这条记忆。
#[test]
fn rules_memories_tasks_and_tips_round_trip() {
    let db = TempWork::new("misc");
    let session = db.create_session("构思", SessionMode::Chat, None, None).unwrap();
    let rule = db.create_rule("  不写破折号  ", "正文中不用「——」。").unwrap();
    assert_eq!(rule.rule_name, "不写破折号");
    assert_eq!(db.rules().unwrap().len(), 1);
    db.update_rule(&AgentRule {
        is_enabled: false,
        ..rule.clone()
    })
    .unwrap();
    assert!(!db.rules().unwrap()[0].is_enabled);
    db.delete_rule(rule.id).unwrap();

    assert!(
        db.add_memory(MemoryKind::Style, MemoryPriority::Core, " 短句为主 ", None)
            .unwrap()
            .is_some()
    );
    // 重复内容不新增。
    assert_eq!(
        db.add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
            .unwrap(),
        None
    );
    // 空内容忽略。
    assert_eq!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "   ", None)
            .unwrap(),
        None
    );
    // 来源会话存在时记下来；会话已被删除时留空，而不是拒绝这条记忆。
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来自会话", Some(session.id))
            .unwrap()
            .is_some()
    );
    assert!(
        db.add_memory(MemoryKind::Fact, MemoryPriority::Context, "来自已删除的会话", Some(999))
            .unwrap()
            .is_some()
    );
    let memories = db.memories().unwrap();
    assert_eq!(memories.len(), 3);
    assert_eq!(memories[0].memory_content, "短句为主");
    assert_eq!(memories[0].memory_scope, Scope::Work);
    assert_eq!(memories[0].work_id, Some(db.work_id()));
    assert_eq!(memories[1].source_session_id, Some(session.id));
    assert_eq!(memories[2].source_session_id, None);
    db.update_memory(&Memory {
        memory_priority: MemoryPriority::Context,
        ..memories[0].clone()
    })
    .unwrap();
    assert_eq!(db.memories().unwrap()[0].memory_priority, MemoryPriority::Context);
    for memory in db.memories().unwrap() {
        db.delete_memory(memory.id).unwrap();
    }
    assert!(db.memories().unwrap().is_empty());

    let task = db.create_task(" 补完第三卷大纲 ", TaskSource::Ai).unwrap();
    assert_eq!(task.task_title, "补完第三卷大纲");
    assert_eq!(task.work_id, Some(db.work_id()));
    db.set_task_status(task.id, TaskStatus::Done).unwrap();
    assert_eq!(db.tasks().unwrap()[0].task_status, TaskStatus::Done);
    assert_eq!(db.tasks().unwrap()[0].work_id, Some(db.work_id()));
    db.delete_task(task.id).unwrap();

    let tip = db.create_tip("  雨夜追车  ").unwrap();
    assert_eq!(tip.tip_content, "雨夜追车");
    assert_eq!(db.tips().unwrap().len(), 1);
    db.delete_tip(tip.id).unwrap();
    assert!(db.tips().unwrap().is_empty());
}

/// 技能的安装、升级与历史。
///
/// 同一个调用名只能装一次；再次安装要么报错，要么升级并留一条历史。
#[test]
fn skills_install_upgrade_and_keep_history() {
    let db = TempWork::new("skill");
    let (installed, existed) = db.install_skill(&sample_skill("chapter-writing", "v1"), false).unwrap();
    assert!(!existed);
    assert_eq!(installed.skill_version, 1);
    assert_eq!(installed.skill_references.len(), 1);
    assert_eq!(
        installed.skill_references[0].reference_size,
        "300 字一个爽点".len() as i64
    );
    assert_eq!(
        db.skill_by_call_name("chapter-writing").unwrap().unwrap().id,
        installed.id
    );

    assert!(db.install_skill(&sample_skill("chapter-writing", "v2"), false).is_err());
    let (upgraded, existed) = db.install_skill(&sample_skill("chapter-writing", "v2"), true).unwrap();
    assert!(existed);
    assert_eq!(upgraded.id, installed.id);
    assert_eq!(upgraded.skill_version, 2);
    assert_eq!(upgraded.skill_body, "v2");
    assert_eq!(db.skills().unwrap()[0].skill_references.len(), 1);

    let history = db.skill_revisions(installed.id).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].revision_kind, SkillRevisionKind::Upgrade);
    assert_eq!(history[1].revision_kind, SkillRevisionKind::Install);
    assert_eq!(history[1].revision_files[0].0, "density.md");

    assert_eq!(
        db.reference(installed.id, "density.md")
            .unwrap()
            .unwrap()
            .reference_content,
        "300 字一个爽点"
    );
    assert_eq!(db.reference(installed.id, "missing.md").unwrap(), None);
    db.set_skill_state(installed.id, false, true).unwrap();
    let revoked = db.skill(installed.id).unwrap().unwrap();
    assert!(!revoked.is_enabled && revoked.is_revoked);
    db.delete_skill(installed.id).unwrap();
    assert!(db.skills().unwrap().is_empty());
}

/// 内置技能不能删，只能停用。
#[test]
fn builtin_skills_cannot_be_deleted() {
    let db = TempWork::new("builtin");
    let mut builtin = sample_skill("builtin-one", "正文");
    builtin.is_builtin = true;
    let (installed, _) = db.install_skill(&builtin, true).unwrap();
    assert!(db.delete_skill(installed.id).is_err());
    db.set_skill_state(installed.id, false, false).unwrap();
    assert!(!db.skill(installed.id).unwrap().unwrap().is_enabled);
}
