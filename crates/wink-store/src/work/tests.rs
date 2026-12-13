//! 作品库的测试。

use std::path::PathBuf;

use wink_core::ai::{
    AgentRule, Memory, MemoryKind, MemoryPriority, Message, MessageKind, ReferenceKind, Scope, SessionMode, Skill,
    SkillReference, SkillRevisionKind,
};
use wink_core::model::{
    BehaviorTag, ChangeSource, ChapterKind, ChapterStatus, EntityKind, EntityRef, ForeshadowStatus, Outline,
    TaskSource, TaskStatus,
};
use wink_core::text::{HeadingAlign, NumberStyle};

use super::WorkDb;
use crate::Store;
use crate::paths::Paths;
use crate::work::{ExportFormat, ExportOptions};

/// 一个带作品库的临时目录：测试结束时先关闭两个库再删目录（Windows 上打开的文件删不掉）。
struct TempWork {
    store: Option<Store>,
    db: Option<WorkDb>,
    root: PathBuf,
}

impl std::ops::Deref for TempWork {
    type Target = WorkDb;

    fn deref(&self) -> &WorkDb {
        self.db.as_ref().expect("作品库已关闭")
    }
}

impl Drop for TempWork {
    fn drop(&mut self) {
        self.db = None;
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn db() -> TempWork {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("wink-work-test-{}-{serial}", std::process::id()));
    let store = Store::open(Paths::new(&root)).unwrap();
    let work = store.create_work("测试", "").unwrap();
    let db = store.open_work(work.id).unwrap();
    TempWork {
        store: Some(store),
        db: Some(db),
        root,
    }
}

#[test]
fn chapters_form_a_tree_with_word_counts() {
    let db = db();
    let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
    let a = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
        .unwrap();
    let b = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "异变", None)
        .unwrap();
    assert_eq!((a.sort_order, b.sort_order), (0, 1));

    let mut edited = a.clone();
    edited.chapter_content = "你好，世界！Hello world。".to_owned();
    edited.chapter_status = ChapterStatus::Done;
    edited.chapter_tension = 99;
    db.update_chapter(&edited).unwrap();
    let back = db.chapter(a.id).unwrap().unwrap();
    assert_eq!(back.chapter_content, "你好，世界！Hello world。");
    assert_eq!(back.word_count, 6, "四个中文字符 + 两个拉丁词");
    assert_eq!(back.chapter_status, ChapterStatus::Done);
    assert_eq!(back.chapter_tension, 10);
    assert!(back.updated_at >= a.updated_at);
    assert_eq!(db.total_word_count().unwrap(), back.word_count);

    db.move_chapter(b.id, None, 0).unwrap();
    let all = db.chapters().unwrap();
    assert_eq!(all.iter().find(|chapter| chapter.id == b.id).unwrap().parent_id, None);
    db.delete_chapter(volume.id).unwrap();
    assert_eq!(db.chapter(a.id).unwrap(), None);
    assert!(db.update_chapter(&edited).is_err());
}

#[test]
fn outline_and_beats_round_trip() {
    let db = db();
    assert_eq!(db.outline().unwrap(), Outline::default());
    let outline = Outline {
        outline_premise: "前提".to_owned(),
        outline_goal: "目标".to_owned(),
        ..Outline::default()
    };
    db.save_outline(&outline).unwrap();
    db.save_outline(&Outline {
        outline_goal: "新目标".to_owned(),
        ..outline
    })
    .unwrap();
    assert_eq!(db.outline().unwrap().outline_premise, "前提");
    assert_eq!(db.outline().unwrap().outline_goal, "新目标");

    let beat = db.create_beat("第 3 年冬", "主角失去导师").unwrap();
    let second = db.create_beat("第 4 年春", "").unwrap();
    assert_eq!((beat.sort_order, second.sort_order), (0, 1));
    let mut edited = beat.clone();
    edited.estimated_chapters = -4;
    edited.beat_result = "导师留下遗物".to_owned();
    db.update_beat(&edited).unwrap();
    assert_eq!(db.beats().unwrap()[0].estimated_chapters, 0);
    assert_eq!(db.beats().unwrap()[0].beat_result, "导师留下遗物");
    db.delete_beat(beat.id).unwrap();
    assert_eq!(db.beats().unwrap().len(), 1);
}

#[test]
fn characters_keep_their_full_profile() {
    let db = db();
    let hero = db.create_character(" 林渊 ").unwrap();
    assert_eq!(hero.character_name, "林渊");
    let mut edited = hero.clone();
    edited.character_role = "主角".to_owned();
    edited.character_behavior_tags = vec![BehaviorTag {
        behavior_tag: "沉默".to_owned(),
        trigger_context: "被追问身世时".to_owned(),
    }];
    edited.character_aliases = vec!["渊哥".to_owned()];
    edited.knowledge_boundary = "不知道父亲还活着".to_owned();
    db.update_character(&edited).unwrap();
    let back = db.character(hero.id).unwrap().unwrap();
    assert_eq!(back.character_role, "主角");
    assert_eq!(back.character_behavior_tags[0].trigger_context, "被追问身世时");
    assert_eq!(back.character_aliases, ["渊哥"]);
    assert_eq!(back.knowledge_boundary, "不知道父亲还活着");
    db.delete_character(hero.id).unwrap();
    assert!(db.characters().unwrap().is_empty());
}

#[test]
fn entities_relations_and_deletion() {
    let db = db();
    let hero = db.create_character("林渊").unwrap();
    let sword = db.create_entity(EntityKind::Item, "断剑").unwrap();
    let city = db.create_entity(EntityKind::Location, "临渊城").unwrap();
    let mut edited = sword.clone();
    edited.entity_tags = vec!["武器".to_owned()];
    edited.entity_properties = serde_json::json!({ "level": 3 });
    db.update_entity(&edited).unwrap();
    assert_eq!(db.entity(sword.id).unwrap().unwrap().entity_properties["level"], 3);
    assert_eq!(db.entities_of(EntityKind::Item).unwrap().len(), 1);

    let relation = db
        .create_relation(
            EntityRef::new(EntityKind::Character, hero.id),
            EntityRef::new(EntityKind::Item, sword.id),
            "持有",
        )
        .unwrap();
    assert_eq!(
        db.entity_name(EntityRef::new(EntityKind::Character, hero.id))
            .unwrap()
            .as_deref(),
        Some("林渊")
    );
    assert_eq!(
        db.relations_of(EntityRef::new(EntityKind::Item, sword.id))
            .unwrap()
            .len(),
        1
    );
    let mut terminated = relation.clone();
    terminated.is_active = false;
    terminated.change_reason = "断剑被夺".to_owned();
    db.update_relation(&terminated).unwrap();
    assert!(db.relations(true).unwrap().is_empty());
    assert_eq!(db.relations(false).unwrap()[0].change_reason, "断剑被夺");

    db.delete_entity(sword.id).unwrap();
    assert!(db.relations(false).unwrap().is_empty());
    // 删除人物时，指向它的关系也消失。
    let to_city = db
        .create_relation(
            EntityRef::new(EntityKind::Character, hero.id),
            EntityRef::new(EntityKind::Location, city.id),
            "居住",
        )
        .unwrap();
    db.delete_character(hero.id).unwrap();
    assert_eq!(db.relation(to_city.id).unwrap(), None);
}

#[test]
fn foreshadowings_are_ordered_as_a_ledger() {
    let db = db();
    let a = db.create_foreshadowing("玉佩", "母亲留下的玉佩会发光").unwrap();
    let b = db.create_foreshadowing("老仆", "老仆其实会武").unwrap();
    let mut planted = b.clone();
    planted.foreshadow_status = ForeshadowStatus::Planted;
    db.update_foreshadowing(&planted).unwrap();
    let order: Vec<String> = db
        .foreshadowings()
        .unwrap()
        .into_iter()
        .map(|item| item.foreshadow_title)
        .collect();
    assert_eq!(order, ["玉佩", "老仆"]);
    let mut paid = a.clone();
    paid.foreshadow_status = ForeshadowStatus::Paid;
    paid.foreshadow_payoff = "玉佩是开启祖地的钥匙".to_owned();
    db.update_foreshadowing(&paid).unwrap();
    let order: Vec<String> = db
        .foreshadowings()
        .unwrap()
        .into_iter()
        .map(|item| item.foreshadow_title)
        .collect();
    assert_eq!(order, ["老仆", "玉佩"]);
    db.delete_foreshadowing(a.id).unwrap();
    assert_eq!(db.foreshadowings().unwrap().len(), 1);
}

#[test]
fn documents_form_a_folder_tree() {
    let db = db();
    let folder = db.create_document(None, true, "世界观").unwrap();
    let doc = db.create_document(Some(folder.id), false, "力量体系").unwrap();
    let mut edited = doc.clone();
    edited.document_content = "# 体系\n\n九品制。".to_owned();
    db.update_document(&edited).unwrap();
    assert_eq!(db.documents().unwrap().len(), 2);
    assert_eq!(db.documents().unwrap()[1].document_content, "# 体系\n\n九品制。");
    db.delete_document(folder.id).unwrap();
    assert_eq!(db.documents().unwrap().len(), 0);
}

#[test]
fn revisions_are_newest_first_and_pruned() {
    let db = db();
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
    db.delete_chapter(chapter.id).unwrap();
    assert!(db.revisions(chapter.id).unwrap().is_empty());
}

#[test]
fn story_states_keep_the_latest_snapshots() {
    let db = db();
    for i in 0..5 {
        db.add_story_state(None, &format!("第 {i} 份"), &serde_json::json!({ "i": i }))
            .unwrap();
    }
    let states = db.story_states(2).unwrap();
    assert_eq!(states.len(), 2);
    assert_eq!(states[0].state_summary, "第 4 份");
    assert_eq!(states[0].state_payload["i"], 4);
}

#[test]
fn sessions_and_messages_round_trip() {
    let db = db();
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

#[test]
fn rules_memories_tasks_and_tips_round_trip() {
    let db = db();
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
    assert_eq!(
        db.add_memory(MemoryKind::Style, MemoryPriority::Core, "短句为主", None)
            .unwrap(),
        None
    );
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

#[test]
fn skills_install_upgrade_and_keep_history() {
    let db = db();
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

#[test]
fn builtin_skills_cannot_be_deleted() {
    let db = db();
    let mut builtin = sample_skill("builtin-one", "正文");
    builtin.is_builtin = true;
    let (installed, _) = db.install_skill(&builtin, true).unwrap();
    assert!(db.delete_skill(installed.id).is_err());
    db.set_skill_state(installed.id, false, false).unwrap();
    assert!(!db.skill(installed.id).unwrap().unwrap().is_enabled);
}

#[test]
fn exporting_writes_the_chapters_in_order_with_numbered_headings() {
    let db = db();
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut first = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    first.chapter_content = "他背着断剑下山。".to_owned();
    first.chapter_outline = "主角离开青石镇。".to_owned();
    db.update_chapter(&first).unwrap();
    let mut second = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "夜雨", None)
        .unwrap();
    second.chapter_content = "雨下了三天。".to_owned();
    db.update_chapter(&second).unwrap();

    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 2);
    assert!(result.export_text.contains("第一卷 少年游"), "{}", result.export_text);
    assert!(result.export_text.contains("第一章 下山"), "{}", result.export_text);
    assert!(result.export_text.contains("第二章 夜雨"), "{}", result.export_text);
    assert!(result.export_text.contains("他背着断剑下山。"));
    // 默认不导出章纲。
    assert!(!result.export_text.contains("主角离开青石镇。"));
    // 卷号重新排，章号在同一卷里连续。
    assert!(result.export_text.find("第一章").unwrap() < result.export_text.find("第二章").unwrap());
}

#[test]
fn exporting_can_use_arabic_numbers_and_markdown_headings() {
    let db = db();
    let volume = db.create_chapter(None, ChapterKind::Volume, "少年游", None).unwrap();
    let mut chapter = db
        .create_chapter(Some(volume.id), ChapterKind::Chapter, "下山", None)
        .unwrap();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();

    let options = ExportOptions {
        export_format: ExportFormat::Markdown,
        number_style: NumberStyle::Arabic,
        heading_align: HeadingAlign::Left,
        ..ExportOptions::default()
    };
    let result = db.export(&options).unwrap();
    assert!(result.export_text.contains("# 第1卷 少年游"), "{}", result.export_text);
    assert!(result.export_text.contains("## 第1章 下山"), "{}", result.export_text);
}

#[test]
fn exporting_can_include_the_outline_and_the_documents() {
    let db = db();
    let mut chapter = db.create_chapter(None, ChapterKind::Chapter, "下山", None).unwrap();
    chapter.chapter_outline = "主角离开青石镇。".to_owned();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();
    let mut document = db.create_document(None, false, "力量体系").unwrap();
    document.document_content = "九品制。".to_owned();
    db.update_document(&document).unwrap();
    db.save_outline(&Outline {
        outline_premise: "断剑里封着剑意。".to_owned(),
        ..Outline::default()
    })
    .unwrap();

    let options = ExportOptions {
        include_outline: true,
        include_documents: true,
        include_story_outline: true,
        ..ExportOptions::default()
    };
    let result = db.export(&options).unwrap();
    assert!(result.export_text.contains("【章纲】"), "{}", result.export_text);
    assert!(result.export_text.contains("主角离开青石镇。"));
    assert!(result.export_text.contains("九品制。"), "{}", result.export_text);
    assert!(result.export_text.contains("【核心前提】"), "{}", result.export_text);
    assert!(result.export_text.contains("断剑里封着剑意。"));
}

#[test]
fn exporting_skips_deleted_chapters() {
    let db = db();
    let mut chapter = db.create_chapter(None, ChapterKind::Chapter, "下山", None).unwrap();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();
    db.delete_chapter(chapter.id).unwrap();
    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 0);
    assert!(!result.export_text.contains("下山"));
}
