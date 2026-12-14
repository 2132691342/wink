//! 作品库的内容侧：章节树、大纲与节拍、人物、实体与关系、伏笔、文档。

mod support;

use support::TempWork;

use wink_core::model::{BehaviorTag, ChapterKind, ChapterStatus, EntityKind, EntityRef, ForeshadowStatus, Outline};

/// 章节树：卷 / 章的层级、排序、字数与状态。
///
/// 字数由存储层重算（调用方传的值不算数），张力值被夹在 0–10，
/// 这两条是业务不变量，写在这里钉死。
#[test]
fn chapters_form_a_tree_with_word_counts() {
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

/// 审计字段：新建时记下创建者，改动后记下改动人。
///
/// wink 没有登录，所以「谁」是改动来源（用户 / AI / 导入 / 回滚）。
/// 这一列如果一直是空串，版本历史里就分不清哪段是 AI 写的。
#[test]
fn audit_columns_record_who_changed_the_chapter() {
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
#[test]
fn outline_and_beats_round_trip() {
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
#[test]
fn characters_keep_their_full_profile() {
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

/// 实体与关系：关系是有向的、可终止的，删实体连带删关系。
///
/// 人物不在实体表里，所以关系指向人物时要跨表查名字。
#[test]
fn entities_relations_and_deletion() {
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
#[test]
fn foreshadowings_are_ordered_as_a_ledger() {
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
#[test]
fn documents_form_a_folder_tree() {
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
