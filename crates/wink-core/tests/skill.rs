//! `SKILL.md` 技能包的解析、生成与调用名。
//!
//! 技能包是外部可以改的文件，所以解析要宽容、校验要严格；调用名必须稳定，
//! 否则用户改一次名字，模型记住的工具名就失效了。

use wink_core::skill::{SkillMeta, SkillPack, call_name, is_valid_call_name, parse, render, sha256_hex};

const SOURCE: &str = "---\nname: 章节写作\nwhen_to_use: 适用于小说：编写、续写或修改章节正文。\ndescription: 章节正文写作阶段的规则。\nmetadata:\n  category: 结构\n  version: 3\n---\n# 章节写作\n\n承接上一章的钩子。\n";

/// 解析 frontmatter 与正文，字段可写在顶层或 `metadata` 下。
#[test]
fn parse_reads_frontmatter_and_body() {
    let pack = parse(SOURCE).unwrap();
    assert_eq!(pack.skill_meta.skill_name, "章节写作");
    assert_eq!(pack.skill_meta.when_to_use, "适用于小说：编写、续写或修改章节正文。");
    assert_eq!(pack.skill_meta.skill_description, "章节正文写作阶段的规则。");
    assert_eq!(pack.skill_meta.skill_category, "结构");
    assert_eq!(pack.skill_meta.skill_version, Some(3));
    assert_eq!(pack.skill_body, "# 章节写作\n\n承接上一章的钩子。");
}

/// 兼容带 BOM、CRLF 换行与省略号的字段写法。
#[test]
fn parse_accepts_crlf_and_bom() {
    let pack = parse("\u{feff}---\r\nname: A\r\n---\r\nbody\r\n").unwrap();
    assert_eq!(pack.skill_meta.skill_name, "A");
    assert_eq!(pack.skill_body, "body");

    let pack = parse("---\nname: A\nwhen-to-use: B\ncategory: C\n---\nx").unwrap();
    assert_eq!(pack.skill_meta.when_to_use, "B");
    assert_eq!(pack.skill_meta.skill_category, "C");
}

/// 缺 `name`、frontmatter 没闭合、YAML 坏了，一律拒绝：技能包坏了就不该被装进作品。
#[test]
fn parse_rejects_malformed_files() {
    assert!(parse("没有 frontmatter").is_err());
    assert!(parse("---\nname: A\n没有结束标记").is_err());
    assert!(parse("---\nname: A\n  bad: [indent\n---\nx").is_err());
    assert!(parse("---\ndescription: 没有名字\n---\nx").is_err());
    assert!(parse("---\nname: '  '\n---\nx").is_err());
}

/// 生成的内容能读回来，且多行字段仍然读得懂。
#[test]
fn render_round_trips() {
    let pack = parse(SOURCE).unwrap();
    let text = render(&pack);
    assert!(text.starts_with("---\nname: \"章节写作\"\n"), "{text}");
    assert_eq!(parse(&text).unwrap(), pack);

    let pack = SkillPack {
        skill_meta: SkillMeta {
            skill_name: "多行".to_owned(),
            skill_description: "第一行\n第二行: 带冒号".to_owned(),
            ..SkillMeta::default()
        },
        skill_body: "正文".to_owned(),
    };
    assert_eq!(parse(&render(&pack)).unwrap(), pack);
}

/// 可选字段省略时不影响解析。
#[test]
fn parse_defaults_optional_fields() {
    let pack = parse("---\nname: 极简\n---\n").unwrap();
    assert_eq!(
        pack.skill_meta,
        SkillMeta {
            skill_name: "极简".to_owned(),
            ..SkillMeta::default()
        }
    );
    assert!(pack.skill_body.is_empty());
}

/// 调用名从显示名生成：英文转小写连字符，中文用内容哈希，保证同一个名字永远得到同一个调用名。
#[test]
fn call_names_are_stable() {
    assert_eq!(call_name("Chapter Writing", None), "chapter-writing");
    assert_eq!(call_name("ChapterWriting", None), "chapter-writing");
    assert_eq!(call_name("chapter_writing", None), "chapter_writing");
    assert_eq!(call_name("  章节写作  ", None), call_name("章节写作", None));

    let hashed = call_name("章节写作", None);
    assert!(hashed.starts_with("skill-") && hashed.len() == 14, "{hashed}");
    assert!(is_valid_call_name(&hashed));
    // 同一个显示名反复算，调用名不变。
    assert_eq!(call_name("章节写作", None), hashed);

    // 显式给的调用名优先，但必须是合法的。
    assert_eq!(call_name("章节写作", Some("My_Skill-1")), "my_skill-1");
    assert_eq!(call_name("章节写作", Some("不合法 名")), hashed);
}

/// 调用名的合法性规则：ASCII 字母数字与 `-_`，不以 `-` 开头，长度不超过 64。
#[test]
fn call_name_validation_matches_the_documented_rule() {
    assert!(is_valid_call_name("a"));
    assert!(is_valid_call_name("Skill_1-2"));
    assert!(!is_valid_call_name(""));
    assert!(!is_valid_call_name("-lead"));
    assert!(!is_valid_call_name("有中文"));
    assert!(!is_valid_call_name("has space"));
    assert!(!is_valid_call_name(&"a".repeat(65)));
}

/// 摘要用的哈希：同样的字节永远得到同样的摘要。
#[test]
fn sha256_matches_the_known_digest() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
