//! `SKILL.md` 技能包的解析（[`parse`]）与生成（[`render`]）：开头是 YAML frontmatter（`name`
//! 必填，可带 `when_to_use`、`description`、`metadata.category`），之后是正文；附件在 `references/`
//! 下，运行时按需读取。「调用名」是工具的有效名称：中文技能名得到内容哈希生成的稳定名字。

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{Error, Result};

/// frontmatter 里的字段。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkillMeta {
    /// 显示名，必填（`SKILL.md` frontmatter 的 `name`）。
    #[serde(rename = "name")]
    pub skill_name: String,
    /// 调用名；省略时由 [`call_name`] 从显示名生成。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call_name: Option<String>,
    /// 何时使用：智能体据此判断要不要加载这个技能。
    #[serde(default, alias = "when-to-use")]
    pub when_to_use: String,
    /// 描述：这个技能做什么。
    #[serde(default)]
    pub skill_description: String,
    /// 分类。
    #[serde(default)]
    pub skill_category: String,
    /// 版本号；省略时由安装方从 1 起编。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_version: Option<i64>,
}

/// 一个技能包：`SKILL.md` 的 frontmatter 加正文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillPack {
    /// frontmatter。
    pub skill_meta: SkillMeta,
    /// 正文（不含 frontmatter）。
    pub skill_body: String,
}

/// frontmatter 里的 `metadata`。
#[derive(Debug, Default, Deserialize)]
struct Metadata {
    #[serde(default, rename = "category")]
    skill_category: Option<String>,
    #[serde(default, rename = "version")]
    skill_version: Option<i64>,
}

/// 解析时用的中间结构：键沿用 `SKILL.md` frontmatter 的标准写法（`name`、`description`……）。
#[derive(Debug, Default, Deserialize)]
struct RawMeta {
    #[serde(default, rename = "name")]
    skill_name: Option<String>,
    #[serde(default)]
    call_name: Option<String>,
    #[serde(default, alias = "when-to-use")]
    when_to_use: Option<String>,
    #[serde(default, rename = "description")]
    skill_description: Option<String>,
    #[serde(default, rename = "category")]
    skill_category: Option<String>,
    #[serde(default, rename = "version")]
    skill_version: Option<i64>,
    #[serde(default, rename = "metadata")]
    skill_metadata: Option<Metadata>,
}

/// 解析 `SKILL.md` 的内容。
/// # Errors
/// 文件不是以 `---` 开头、frontmatter 没有结束标记、YAML 无法解析，或缺少 `name` 字段。
pub fn parse(source: &str) -> Result<SkillPack> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let source = source.strip_prefix("---\n").or_else(|| source.strip_prefix("---\r\n"));
    let Some(rest) = source else {
        return Err(Error::Parse("SKILL.md 必须以 `---` 开头的 frontmatter 起始".to_owned()));
    };
    let mut offset = 0;
    let mut end = None;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.trim_end() == "---" {
            end = Some((offset, offset + line.len()));
            break;
        }
        offset += line.len();
    }
    let Some((yaml_end, body_start)) = end else {
        return Err(Error::Parse("SKILL.md 的 frontmatter 没有结束的 `---`".to_owned()));
    };
    let raw: RawMeta = serde_yaml_ng::from_str(&rest[..yaml_end])
        .map_err(|error| Error::Parse(format!("SKILL.md 的 frontmatter 无法解析：{error}")))?;
    let skill_name = raw.skill_name.unwrap_or_default().trim().to_owned();
    if skill_name.is_empty() {
        return Err(Error::Parse("SKILL.md 的 frontmatter 缺少 name".to_owned()));
    }
    let metadata = raw.skill_metadata.unwrap_or_default();
    let meta = SkillMeta {
        skill_name,
        call_name: raw
            .call_name
            .map(|call_name| call_name.trim().to_owned())
            .filter(|call_name| !call_name.is_empty()),
        when_to_use: raw.when_to_use.unwrap_or_default().trim().to_owned(),
        skill_description: raw.skill_description.unwrap_or_default().trim().to_owned(),
        skill_category: raw
            .skill_category
            .or(metadata.skill_category)
            .unwrap_or_default()
            .trim()
            .to_owned(),
        skill_version: raw.skill_version.or(metadata.skill_version),
    };
    let skill_body = rest[body_start..].trim_matches(|c| c == '\n' || c == '\r').to_owned();
    Ok(SkillPack {
        skill_meta: meta,
        skill_body,
    })
}

/// 把技能包写回 `SKILL.md` 的内容：frontmatter 在前，正文在后，以换行结尾。
pub fn render(pack: &SkillPack) -> String {
    let mut out = String::with_capacity(pack.skill_body.len() + 256);
    out.push_str("---\n");
    out.push_str(&yaml_line("name", &pack.skill_meta.skill_name));
    if let Some(call_name) = &pack.skill_meta.call_name {
        out.push_str(&yaml_line("call_name", call_name));
    }
    if !pack.skill_meta.when_to_use.is_empty() {
        out.push_str(&yaml_line("when_to_use", &pack.skill_meta.when_to_use));
    }
    if !pack.skill_meta.skill_description.is_empty() {
        out.push_str(&yaml_line("description", &pack.skill_meta.skill_description));
    }
    if !pack.skill_meta.skill_category.is_empty() || pack.skill_meta.skill_version.is_some() {
        out.push_str("metadata:\n");
        if !pack.skill_meta.skill_category.is_empty() {
            out.push_str(&yaml_line("  category", &pack.skill_meta.skill_category));
        }
        if let Some(version) = pack.skill_meta.skill_version {
            out.push_str(&format!("  version: {version}\n"));
        }
    }
    out.push_str("---\n");
    if !pack.skill_body.is_empty() {
        out.push_str(&pack.skill_body);
        out.push('\n');
    }
    out
}

/// 一行 YAML 标量：单行的值加引号，多行的值用缩进的块。
fn yaml_line(key: &str, value: &str) -> String {
    if value.contains('\n') {
        let mut out = format!("{key}: |-\n");
        for line in value.lines() {
            out.push_str("  ");
            out.push_str(line);
            out.push('\n');
        }
        out
    } else {
        format!(
            "{key}: {}\n",
            serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
        )
    }
}

/// 调用名允许的字符：字母、数字、下划线、连字符；不以连字符开头；最长 64 个字符。
pub fn is_valid_call_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// 技能的工具调用名。`explicit` 有效时直接使用；名称只含字母数字时按单词连字符化；
/// 含中文等字符时用内容哈希生成稳定的 `skill-xxxxxxxx`。
pub fn call_name(name: &str, explicit: Option<&str>) -> String {
    if let Some(explicit) = explicit.map(str::trim)
        && is_valid_call_name(explicit)
    {
        return explicit.to_ascii_lowercase();
    }
    let mut slug = String::new();
    let mut ascii_only = true;
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            if !slug.is_empty() && !slug.ends_with('-') && !slug.ends_with('_') && c.is_ascii_uppercase() {
                // 驼峰边界：`ChapterWriting` → `chapter-writing`。
                slug.push('-');
            }
            slug.push(c.to_ascii_lowercase());
        } else if c == '_' || c == '-' {
            if !slug.ends_with('-') && !slug.ends_with('_') {
                slug.push(c);
            }
        } else if c.is_whitespace() {
            if !slug.is_empty() && !slug.ends_with('-') {
                slug.push('-');
            }
        } else {
            ascii_only = false;
        }
    }
    let slug = slug.trim_matches('-').to_owned();
    if ascii_only && !slug.is_empty() && !slug.starts_with(|c: char| c.is_ascii_digit()) {
        return slug.chars().take(64).collect();
    }
    format!("skill-{}", &sha256_hex(name.trim().as_bytes())[..8])
}

/// 内容的 SHA-256，小写十六进制。
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "---\nname: 章节写作\nwhen_to_use: 适用于小说：编写、续写或修改章节正文。\ndescription: 章节正文写作阶段的规则。\nmetadata:\n  category: 结构\n  version: 3\n---\n# 章节写作\n\n承接上一章的钩子。\n";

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

    #[test]
    fn parse_accepts_crlf_and_bom() {
        let source = "\u{feff}---\r\nname: A\r\n---\r\nbody\r\n";
        let pack = parse(source).unwrap();
        assert_eq!(pack.skill_meta.skill_name, "A");
        assert_eq!(pack.skill_body, "body");
    }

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

    #[test]
    fn parse_accepts_top_level_category_and_dashed_keys() {
        let pack = parse("---\nname: A\nwhen-to-use: B\ncategory: C\n---\nx").unwrap();
        assert_eq!(pack.skill_meta.when_to_use, "B");
        assert_eq!(pack.skill_meta.skill_category, "C");
    }

    #[test]
    fn parse_rejects_malformed_files() {
        assert!(parse("没有 frontmatter").is_err());
        assert!(parse("---\nname: A\n没有结束标记").is_err());
        assert!(parse("---\nname: A\n  bad: [indent\n---\nx").is_err());
        assert!(parse("---\ndescription: 没有名字\n---\nx").is_err());
        assert!(parse("---\nname: '  '\n---\nx").is_err());
    }

    #[test]
    fn render_round_trips() {
        let pack = parse(SOURCE).unwrap();
        let text = render(&pack);
        assert!(text.starts_with("---\nname: \"章节写作\"\n"), "{text}");
        assert_eq!(parse(&text).unwrap(), pack);
    }

    #[test]
    fn render_keeps_multiline_values_readable() {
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

    #[test]
    fn call_names_are_ascii_and_stable() {
        assert_eq!(call_name("Chapter Writing", None), "chapter-writing");
        assert_eq!(call_name("ChapterWriting", None), "chapter-writing");
        assert_eq!(call_name("chapter_writing", None), "chapter_writing");
        assert_eq!(call_name("  章节写作  ", None), call_name("章节写作", None));
        let hashed = call_name("章节写作", None);
        assert!(hashed.starts_with("skill-") && hashed.len() == 14, "{hashed}");
        assert!(is_valid_call_name(&hashed));
        assert_eq!(call_name("章节写作", Some("My_Skill-1")), "my_skill-1");
        assert_eq!(call_name("章节写作", Some("不合法 名")), hashed);
    }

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

    #[test]
    fn sha256_matches_the_known_digest() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
