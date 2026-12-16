//! 核心契约：中文统计与排版、章节编号、技能包解析与调用名、对话报文形状。

use wink_core::chat::{ChatMessage, ChatRole, ToolSpec, Usage};
use wink_core::skill::{SkillMeta, SkillPack, call_name, is_valid_call_name, parse, render, sha256_hex};
use wink_core::text::{HeadingAlign, NumberStyle, TypesetOptions, chapter_heading, chinese_number, stats, typeset};

/// 中文文本处理与技能包的跨 crate 契约。
#[test]
fn text_typesetting_numbering_and_skill_pack_contracts_hold() {
    // 字数统计：中文按字、拉丁按词、数字串按词，阅读时长按 400 字/分钟向上取整。
    let counted = stats("你好，世界！Hello world 2024年。\n\n第二段。");
    assert_eq!(
        (
            counted.cjk,
            counted.latin_words,
            counted.digits,
            counted.digit_runs,
            counted.punctuation,
            counted.paragraphs
        ),
        (8, 2, 4, 1, 4, 2)
    );
    assert_eq!(counted.words(), 11);
    assert_eq!(stats(&"字".repeat(400)).reading_minutes(), 1);
    assert_eq!(stats(&"字".repeat(401)).reading_minutes(), 2);

    // 网文排版：段首缩进两格、全角标点、中文间去空格、引号与省略号归一。
    assert_eq!(
        typeset("  第一段  \n\n\n  \n第二段", &TypesetOptions::web()),
        "\u{3000}\u{3000}第一段\n\u{3000}\u{3000}第二段\n"
    );
    assert_eq!(
        typeset("他说,你好.然后呢?是3.14,不是1,000", &TypesetOptions::web()),
        "\u{3000}\u{3000}他说，你好。然后呢？是3.14，不是1,000\n"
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
    assert_eq!(typeset("甲\n\n乙", &TypesetOptions::script()), "甲\n\n乙\n");
    assert_eq!(typeset("", &TypesetOptions::web()), "");

    // 中文数字与章节标题。
    assert_eq!(chinese_number(0), "零");
    assert_eq!(chinese_number(10), "十");
    assert_eq!(chinese_number(105), "一百零五");
    assert_eq!(chinese_number(2024), "二千零二十四");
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

    // 技能包：解析宽容（BOM、CRLF、连字符字段名），生成可逆，坏内容被拒。
    let source = "---\nname: 章节写作\nwhen_to_use: 写正文时\ndescription: 规则\nmetadata:\n  category: 结构\n  version: 3\n---\n# 章节写作\n\n承接上一章的钩子。\n";
    let pack = parse(source).unwrap();
    assert_eq!(pack.skill_meta.skill_name, "章节写作");
    assert_eq!(pack.skill_meta.skill_category, "结构");
    assert_eq!(pack.skill_meta.skill_version, Some(3));
    assert_eq!(pack.skill_body, "# 章节写作\n\n承接上一章的钩子。");
    assert_eq!(parse(&render(&pack)).unwrap(), pack);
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
    for bad in [
        "没有 frontmatter",
        "---\nname: A\n没有结束标记",
        "---\ndescription: 没有名字\n---\nx",
        "---\nname: '  '\n---\nx",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let multiline = SkillPack {
        skill_meta: SkillMeta {
            skill_name: "多行".to_owned(),
            skill_description: "第一行\n第二行: 带冒号".to_owned(),
            ..SkillMeta::default()
        },
        skill_body: "正文".to_owned(),
    };
    assert_eq!(parse(&render(&multiline)).unwrap(), multiline);

    // 调用名：英文转小写连字符，中文取内容哈希，显式合法值优先且结果稳定。
    assert_eq!(call_name("Chapter Writing", None), "chapter-writing");
    assert_eq!(call_name("chapter_writing", None), "chapter_writing");
    let hashed = call_name("章节写作", None);
    assert!(hashed.starts_with("skill-") && hashed.len() == 14, "{hashed}");
    assert_eq!(call_name("  章节写作  ", None), hashed);
    assert_eq!(call_name("章节写作", Some("My_Skill-1")), "my_skill-1");
    assert_eq!(call_name("章节写作", Some("不合法 名")), hashed);
    assert!(is_valid_call_name("Skill_1-2"));
    assert!(!is_valid_call_name("-lead"));
    assert!(!is_valid_call_name("有中文"));
    assert!(!is_valid_call_name(&"a".repeat(65)));
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );

    // 对话报文：角色字段用供应商标准名；工具 schema 拒绝多余参数；用量总量不含推理 token。
    assert_eq!(
        serde_json::to_string(&ChatMessage::user("你好")).unwrap(),
        r#"{"role":"user","content":"你好"}"#
    );
    assert_eq!(ChatMessage::tool("c1", "chapter_get", "x").message_role, ChatRole::Tool);
    let spec = ToolSpec::object("chapter_get", "读取章节", &["chapter_id"], serde_json::json!({}));
    assert_eq!(spec.tool_parameters["additionalProperties"], false);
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
    assert_eq!((total.input_tokens, total.reasoning_tokens), (11, 7));
    assert_eq!(total.total(), 116);
}
