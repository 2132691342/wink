//! 作品库：章节树、大纲、人物、实体与关系、伏笔、文档，以及智能体侧数据（版本、会话、技能）。
//!
//! 作品库里的东西都围绕「这本书」：内容侧是写作对象，智能体侧是 AI 的上下文与记忆。

mod support;

use support::TempWork;

use wink_core::ai::{
    AgentRule, Memory, MemoryKind, MemoryPriority, Message, MessageKind, ReferenceKind, Scope, SessionMode, Skill,
    SkillReference, SkillRevisionKind,
};
use wink_core::model::{
    BehaviorTag, ChangeSource, ChapterKind, ChapterStatus, EntityKind, EntityRef, ForeshadowStatus, Outline,
    TaskSource, TaskStatus,
};
use wink_core::text::{HeadingAlign, NumberStyle};
use wink_store::work::{ExportFormat, ExportOptions};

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

/// 章节树：卷 / 章的层级、排序、字数与状态。字数由存储层重算（调用方传的值不算数），
/// 张力值被夹在 0–10，这两条是业务不变量，写在这里钉死。
fn step_chapters_form_a_tree_with_word_counts() {
    let db = TempWork::new("chapter");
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

    // 移动章节：改挂到别的卷下。
    db.move_chapter(b.id, None, 0).unwrap();
    let all = db.chapters().unwrap();
    assert_eq!(all.iter().find(|chapter| chapter.id == b.id).unwrap().parent_id, None);

    // 删卷连带删章，删掉的章不能再改。
    db.delete_chapter(volume.id).unwrap();
    assert_eq!(db.chapter(a.id).unwrap(), None);
    assert!(db.update_chapter(&edited).is_err());
}
/// （用户 / AI / 导入 / 回滚）。这一列如果一直是空串，版本历史里就分不清哪段是 AI 写的。
fn step_audit_columns_record_who_changed_the_chapter() {
    let db = TempWork::new("audit");
    let chapter = db.create_chapter(None, ChapterKind::Chapter, "第一章", None).unwrap();
    assert_eq!(chapter.created_by, "user", "新建章节记为用户");
    assert_eq!(chapter.updated_by, "user");

    let mut edited = chapter.clone();
    edited.chapter_content = "AI 写的一段。".to_owned();
    edited.updated_by = wink_core::Actor::Agent.label().to_owned();
    db.update_chapter(&edited).unwrap();
    let back = db.chapter(chapter.id).unwrap().unwrap();
    assert_eq!(back.updated_by, "agent", "AI 改动记在 updated_by");
    assert_eq!(back.created_by, "user", "创建者不跟着变");
}
/// 大纲是单行表；节拍按时间顺序排，估算章数不为负。
fn step_outline_and_beats_round_trip() {
    let db = TempWork::new("outline");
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
/// 人物档案：动机、别名、行为标签、知情边界都要原样存回来。
fn step_characters_keep_their_full_profile() {
    let db = TempWork::new("character");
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
/// 人物不在实体表里，所以关系指向人物时要跨表查名字。
fn step_entities_relations_and_deletion() {
    let db = TempWork::new("relation");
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

    // 终止关系不等于删除：记录留着，只是不再算作有效。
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
/// 伏笔账本按状态排序：没埋下的排前面，已兑现的排后面。
fn step_foreshadowings_are_ordered_as_a_ledger() {
    let db = TempWork::new("foreshadow");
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
/// 设定文档是一棵文件夹树，删文件夹连带删里面的文档。
fn step_documents_form_a_folder_tree() {
    let db = TempWork::new("document");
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
/// 「回滚也能再回滚」靠的是回滚前先把当前内容存一份。
fn step_revisions_are_newest_first_and_pruned() {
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
fn step_story_states_keep_the_latest_snapshots() {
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
fn step_sessions_and_messages_round_trip() {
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
/// 记忆的语义最特别：内容重复不算新增，来源会话没了也不拒绝这条记忆。
fn step_rules_memories_tasks_and_tips_round_trip() {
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
/// 同一个调用名只能装一次；再次安装要么报错，要么升级并留一条历史。
fn step_skills_install_upgrade_and_keep_history() {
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

    // 内置技能不能删，只能停用。
    let mut builtin = sample_skill("builtin-one", "正文");
    builtin.is_builtin = true;
    let (installed, _) = db.install_skill(&builtin, true).unwrap();
    assert!(db.delete_skill(installed.id).is_err());
    db.set_skill_state(installed.id, false, false).unwrap();
    assert!(!db.skill(installed.id).unwrap().unwrap().is_enabled);
}
/// 章节按卷章顺序编号写出，卷号重排、章号在卷内连续。
fn step_exporting_writes_the_chapters_in_order_with_numbered_headings() {
    let db = TempWork::new("export");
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
    assert!(result.export_text.find("第一章").unwrap() < result.export_text.find("第二章").unwrap());
}
/// 编号样式与标题对齐可以切换。
fn step_exporting_can_use_arabic_numbers_and_markdown_headings() {
    let db = TempWork::new("export-md");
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
/// 导出范围可以带上章纲、设定文档与全书大纲。
fn step_exporting_can_include_the_outline_and_the_documents() {
    let db = TempWork::new("export-full");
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
/// 删掉的章节不进导出。
fn step_exporting_skips_deleted_chapters() {
    let db = TempWork::new("export-deleted");
    let mut chapter = db.create_chapter(None, ChapterKind::Chapter, "下山", None).unwrap();
    chapter.chapter_content = "正文".to_owned();
    db.update_chapter(&chapter).unwrap();
    db.delete_chapter(chapter.id).unwrap();
    let result = db.export(&ExportOptions::body_only()).unwrap();
    assert_eq!(result.chapter_count, 0);
    assert!(!result.export_text.contains("下山"));
}
/// 章节树、字数、审计字段、版本历史与故事状态的长链路。
#[test]
fn chapters_audit_revisions_and_story_state_flow() {
    step_chapters_form_a_tree_with_word_counts();
    step_audit_columns_record_who_changed_the_chapter();
    step_revisions_are_newest_first_and_pruned();
    step_story_states_keep_the_latest_snapshots();
}

/// 大纲、节拍、人物、实体关系、伏笔与设定文档的完整读写链路。
#[test]
fn world_building_data_round_trips() {
    step_outline_and_beats_round_trip();
    step_characters_keep_their_full_profile();
    step_entities_relations_and_deletion();
    step_foreshadowings_are_ordered_as_a_ledger();
    step_documents_form_a_folder_tree();
}

/// 会话消息、规则、记忆、待办、灵感与技能安装升级链路。
#[test]
fn agent_session_memory_skill_and_task_flow() {
    step_sessions_and_messages_round_trip();
    step_rules_memories_tasks_and_tips_round_trip();
    step_skills_install_upgrade_and_keep_history();
}

/// 导出：正文按卷章编号，支持 Markdown 与阿拉伯数字，可选章纲、大纲与文档，跳过已删章节。
#[test]
fn exporting_covers_formats_scope_and_deleted_chapters() {
    step_exporting_writes_the_chapters_in_order_with_numbered_headings();
    step_exporting_can_use_arabic_numbers_and_markdown_headings();
    step_exporting_can_include_the_outline_and_the_documents();
    step_exporting_skips_deleted_chapters();
}
