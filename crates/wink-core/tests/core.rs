//! 核心契约：中文排版与统计、技能包解析、跨 crate 枚举与报文约定。

use wink_core::ai::{
    AgentRole, Feature, MemoryKind, MessageKind, Permission, PermissionScope, Protocol, ReferenceKind, SessionMode,
    Slot,
};
use wink_core::chat::{ChatMessage, ChatRole, ReasoningEffort, ToolSpec, Usage};
use wink_core::model::{
    ChangeSource, ChapterKind, ChapterStatus, EntityKind, ForeshadowStatus, WorkOrigin, WorkStatus,
};
use wink_core::skill::{SkillMeta, SkillPack, call_name, is_valid_call_name, parse, render, sha256_hex};
use wink_core::text::{HeadingAlign, NumberStyle, TypesetOptions, chapter_heading, chinese_number, stats, typeset};
use wink_core::{join_list, split_list};

/// 字数统计、中文排版与章节编号。
#[test]
fn chinese_stats_typesetting_and_numbering_follow_reading_conventions() {
    let counted = stats("你好，世界！Hello world 2024年。\n\n第二段。");
    assert_eq!(
        (
            counted.cjk,
            counted.latin_words,
            counted.digits,
            counted.digit_runs,
            counted.punctuation,
            counted.chars,
            counted.paragraphs
        ),
        (8, 2, 4, 1, 4, 22, 2)
    );
    assert_eq!(counted.words(), 11);
    let numbers = stats("3.14 和 1,000");
    assert_eq!((numbers.digit_runs, numbers.cjk, numbers.words()), (4, 1, 5));
    let blank = stats("   \n\t\n");
    assert_eq!(
        (blank.words(), blank.paragraphs, blank.chars, blank.whitespace),
        (0, 0, 0, 6)
    );
    assert_eq!(blank.reading_minutes(), 1);
    assert_eq!(stats(&"字".repeat(400)).reading_minutes(), 1);
    assert_eq!(stats(&"字".repeat(401)).reading_minutes(), 2);

    assert_eq!(
        typeset("  第一段  \n\n\n   \n第二段", &TypesetOptions::web()),
        "\u{3000}\u{3000}第一段\n\u{3000}\u{3000}第二段\n"
    );
    assert_eq!(
        typeset("他说,你好.然后呢?是3.14,不是1,000", &TypesetOptions::web()),
        "\u{3000}\u{3000}他说，你好。然后呢？是3.14，不是1,000\n"
    );
    assert_eq!(
        typeset("Hello, world. 是吧?", &TypesetOptions::web()),
        "\u{3000}\u{3000}Hello, world. 是吧？\n"
    );
    assert_eq!(
        typeset("\"甲\"和\"乙\"", &TypesetOptions::web()),
        "\u{3000}\u{3000}“甲”和“乙”\n"
    );
    assert_eq!(
        typeset("你 好 世 界 a b", &TypesetOptions::web()),
        "\u{3000}\u{3000}你好世界 a b\n"
    );
    assert_eq!(
        typeset("等等...然后--算了—真的", &TypesetOptions::web()),
        "\u{3000}\u{3000}等等\u{2026}\u{2026}然后\u{2014}\u{2014}算了\u{2014}\u{2014}真的\n"
    );
    assert_eq!(
        typeset("嗯。。。", &TypesetOptions::web()),
        "\u{3000}\u{3000}嗯\u{2026}\u{2026}\n"
    );
    assert_eq!(
        typeset("Wait... what? 3.14 a-b —", &TypesetOptions::web()),
        "\u{3000}\u{3000}Wait... what? 3.14 a-b —\n"
    );
    assert_eq!(
        typeset("他说!?真的...吗", &TypesetOptions::web()),
        "\u{3000}\u{3000}他说！？真的\u{2026}\u{2026}吗\n"
    );
    assert_eq!(typeset("甲\n\n乙", &TypesetOptions::script()), "甲\n\n乙\n");
    assert_eq!(typeset("", &TypesetOptions::web()), "");
    assert_eq!(typeset("\n \n", &TypesetOptions::web()), "");
    let deep = TypesetOptions {
        indent: 20,
        ..TypesetOptions::web()
    };
    assert_eq!(typeset("甲", &deep).matches('\u{3000}').count(), 8);
    let mut plain = TypesetOptions::web();
    plain.fullwidth_punctuation = false;
    plain.squeeze_spaces = false;
    plain.normalize_dashes = false;
    plain.indent = 0;
    assert_eq!(typeset("甲,乙.丙", &plain), "甲,乙.丙\n");

    assert_eq!(chinese_number(0), "零");
    assert_eq!(chinese_number(7), "七");
    assert_eq!(chinese_number(10), "十");
    assert_eq!(chinese_number(12), "十二");
    assert_eq!(chinese_number(20), "二十");
    assert_eq!(chinese_number(105), "一百零五");
    assert_eq!(chinese_number(1000), "一千");
    assert_eq!(chinese_number(2024), "二千零二十四");
    assert_eq!(chinese_number(10_000), "一万");
    assert_eq!(chinese_number(100_000), "100000");
    assert_eq!(chapter_heading(12, "开端", NumberStyle::Chinese, "章"), "第十二章 开端");
    assert_eq!(chapter_heading(12, "开端", NumberStyle::Arabic, "章"), "第12章 开端");
    assert_eq!(chapter_heading(3, "", NumberStyle::Chinese, "卷"), "第三卷");
    assert_eq!(
        chapter_heading(2, "后日谈", NumberStyle::Chinese, "番外"),
        "番外二 后日谈"
    );
    assert_eq!(chapter_heading(2, "后日谈", NumberStyle::None, "章"), "后日谈");
    assert_eq!(HeadingAlign::default(), HeadingAlign::Center);
}

/// 技能包解析宽容、生成可逆，调用名稳定且可校验。
#[test]
fn skill_packs_parse_render_and_keep_stable_call_names() {
    let source = "---\nname: 章节写作\nwhen_to_use: 适用于小说：编写、续写或修改章节正文。\ndescription: 章节正文写作阶段的规则。\nmetadata:\n  category: 结构\n  version: 3\n---\n# 章节写作\n\n承接上一章的钩子。\n";
    let pack = parse(source).unwrap();
    assert_eq!(pack.skill_meta.skill_name, "章节写作");
    assert_eq!(pack.skill_meta.when_to_use, "适用于小说：编写、续写或修改章节正文。");
    assert_eq!(pack.skill_meta.skill_description, "章节正文写作阶段的规则。");
    assert_eq!(
        (pack.skill_meta.skill_category.as_str(), pack.skill_meta.skill_version),
        ("结构", Some(3))
    );
    assert_eq!(pack.skill_body, "# 章节写作\n\n承接上一章的钩子。");

    let bom = parse("\u{feff}---\r\nname: A\r\n---\r\nbody\r\n").unwrap();
    assert_eq!(
        (bom.skill_meta.skill_name.as_str(), bom.skill_body.as_str()),
        ("A", "body")
    );
    let dashed = parse("---\nname: A\nwhen-to-use: B\ncategory: C\n---\nx").unwrap();
    assert_eq!(
        (
            dashed.skill_meta.when_to_use.as_str(),
            dashed.skill_meta.skill_category.as_str()
        ),
        ("B", "C")
    );
    let minimal = parse("---\nname: 极简\n---\n").unwrap();
    assert_eq!(
        minimal.skill_meta,
        SkillMeta {
            skill_name: "极简".to_owned(),
            ..SkillMeta::default()
        }
    );
    assert!(minimal.skill_body.is_empty());

    let text = render(&pack);
    assert!(text.starts_with("---\nname: \"章节写作\"\n"), "{text}");
    assert_eq!(parse(&text).unwrap(), pack);
    let multiline = SkillPack {
        skill_meta: SkillMeta {
            skill_name: "多行".to_owned(),
            skill_description: "第一行\n第二行: 带冒号".to_owned(),
            ..SkillMeta::default()
        },
        skill_body: "正文".to_owned(),
    };
    assert_eq!(parse(&render(&multiline)).unwrap(), multiline);
    for bad in [
        "没有 frontmatter",
        "---\nname: A\n没有结束标记",
        "---\nname: A\n  bad: [indent\n---\nx",
        "---\ndescription: 没有名字\n---\nx",
        "---\nname: '  '\n---\nx",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }

    assert_eq!(call_name("Chapter Writing", None), "chapter-writing");
    assert_eq!(call_name("ChapterWriting", None), "chapter-writing");
    assert_eq!(call_name("chapter_writing", None), "chapter_writing");
    assert_eq!(call_name("  章节写作  ", None), call_name("章节写作", None));
    let hashed = call_name("章节写作", None);
    assert!(hashed.starts_with("skill-") && hashed.len() == 14, "{hashed}");
    assert!(is_valid_call_name(&hashed));
    assert_eq!(call_name("章节写作", None), hashed);
    assert_eq!(call_name("章节写作", Some("My_Skill-1")), "my_skill-1");
    assert_eq!(call_name("章节写作", Some("不合法 名")), hashed);
    assert!(is_valid_call_name("a"));
    assert!(is_valid_call_name("Skill_1-2"));
    assert!(!is_valid_call_name(""));
    assert!(!is_valid_call_name("-lead"));
    assert!(!is_valid_call_name("有中文"));
    assert!(!is_valid_call_name("has space"));
    assert!(!is_valid_call_name(&"a".repeat(65)));
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

/// 报文形状、枚举标签与存储值、列表文本形态。
#[test]
fn wire_contracts_and_enum_labels_round_trip() {
    let mut total = Usage {
        input_tokens: 10,
        output_tokens: 5,
        ..Usage::default()
    };
    total.add(&Usage {
        input_tokens: 1,
        cache_read_tokens: 100,
        reasoning_tokens: 7,
        ..Usage::default()
    });
    assert_eq!(total.input_tokens, 11);
    assert_eq!(total.reasoning_tokens, 7);
    assert_eq!(total.total(), 116);

    let spec = ToolSpec::object(
        "chapter_get",
        "读取章节",
        &["id"],
        serde_json::json!({ "id": { "type": "integer" } }),
    );
    assert_eq!(spec.tool_parameters["type"], "object");
    assert_eq!(spec.tool_parameters["required"][0], "id");
    assert_eq!(spec.tool_parameters["additionalProperties"], false);

    let json = serde_json::to_string(&ChatMessage::user("你好")).unwrap();
    assert_eq!(json, r#"{"role":"user","content":"你好"}"#);
    assert_eq!(
        serde_json::from_str::<ChatMessage>(&json).unwrap(),
        ChatMessage::user("你好")
    );
    assert_eq!(ChatMessage::user("你好").message_role, ChatRole::User);
    assert_eq!(ChatMessage::system("你好").message_role, ChatRole::System);
    assert_eq!(ChatMessage::assistant("你好").message_role, ChatRole::Assistant);
    assert_eq!(
        ChatMessage::tool("c1", "chapter_get", "内容").message_role,
        ChatRole::Tool
    );

    for protocol in Protocol::ALL {
        assert_eq!(Protocol::from_label(protocol.label()), Some(protocol));
    }
    for slot in Slot::ALL {
        assert_eq!(Slot::from_key(slot.key()), Some(slot));
        assert!(!slot.hint().is_empty());
    }
    for role in AgentRole::ALL {
        assert_eq!(AgentRole::from_label(role.label()), Some(role));
    }
    for kind in MemoryKind::ALL {
        assert_eq!(MemoryKind::from_label(kind.label()), Some(kind));
    }
    for feature in Feature::ALL {
        assert_eq!(Feature::from_label(feature.label()), Some(feature));
    }
    for mode in SessionMode::ALL {
        assert_eq!(SessionMode::from_label(mode.label()), Some(mode));
    }
    for status in WorkStatus::ALL {
        assert_eq!(WorkStatus::from_label(status.label()), Some(status));
    }
    for origin in WorkOrigin::ALL {
        assert_eq!(WorkOrigin::from_label(origin.label()), Some(origin));
    }
    for kind in EntityKind::ALL {
        assert_eq!(EntityKind::from_key(kind.key()), Some(kind));
    }
    for status in ForeshadowStatus::ALL {
        assert_eq!(ForeshadowStatus::from_label(status.label()), Some(status));
    }
    for kind in [ChapterKind::Volume, ChapterKind::Chapter, ChapterKind::Extra] {
        assert_eq!(ChapterKind::from_label(kind.label()), Some(kind));
    }
    for status in [ChapterStatus::Outline, ChapterStatus::Draft, ChapterStatus::Done] {
        assert_eq!(ChapterStatus::from_label(status.label()), Some(status));
    }
    for source in [
        ChangeSource::Manual,
        ChangeSource::Ai,
        ChangeSource::Humanize,
        ChangeSource::Workflow,
        ChangeSource::Rollback,
        ChangeSource::Import,
    ] {
        assert_eq!(ChangeSource::from_label(source.label()), Some(source));
    }
    for kind in [
        MessageKind::Text,
        MessageKind::ToolCall,
        MessageKind::ToolResult,
        MessageKind::Prompt,
        MessageKind::Error,
    ] {
        assert_eq!(MessageKind::from_key(kind.key()), Some(kind));
    }
    for permission in [Permission::Allow, Permission::Ask, Permission::Deny] {
        assert_eq!(Permission::from_label(permission.label()), Some(permission));
    }
    for scope in [
        PermissionScope::Global,
        PermissionScope::Work,
        PermissionScope::Session,
        PermissionScope::Once,
    ] {
        assert_eq!(PermissionScope::from_label(scope.label()), Some(scope));
    }
    for effort in [ReasoningEffort::Low, ReasoningEffort::Medium, ReasoningEffort::High] {
        assert_eq!(ReasoningEffort::from_label(effort.label()), Some(effort));
    }
    assert_eq!(WorkStatus::from_label("连载中"), None);
    assert_eq!(Slot::from_key("nope"), None);
    assert_eq!(PermissionScope::from_label("nope"), None);
    assert_eq!(ReasoningEffort::from_label("extreme"), None);
    assert_eq!(serde_json::to_string(&WorkStatus::Completed).unwrap(), "\"completed\"");
    assert_eq!(serde_json::to_string(&EntityKind::Item).unwrap(), "\"item\"");
    assert_eq!(
        serde_json::from_str::<ForeshadowStatus>("\"paid\"").unwrap(),
        ForeshadowStatus::Paid
    );

    assert_eq!(ReferenceKind::from_extension("rules.MD"), Some(ReferenceKind::Markdown));
    assert_eq!(ReferenceKind::from_extension("data.json"), Some(ReferenceKind::Json));
    assert_eq!(ReferenceKind::from_extension("README"), None);
    assert_eq!(ReferenceKind::from_extension("a.exe"), None);
    let items = split_list(" 玄幻 , , 热血,群像 ");
    assert_eq!(items, ["玄幻", "热血", "群像"]);
    assert_eq!(join_list(&items), "玄幻, 热血, 群像");
    assert!(split_list(" , ").is_empty());
}
