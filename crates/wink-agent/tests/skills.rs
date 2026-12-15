//! 技能包的导入与导出。
//!
//! 技能包是外部可以改的文件，导入要检查得严；导出不能写到目标目录之外。

mod support;

use support::Fixture;

use std::path::{Path, PathBuf};

use wink_agent::skills::{GitHost, GitLocation, Pack, export_to_dir, from_dir, install, is_reference_name, parse};

/// 一个临时目录，用完删掉。
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(tag: &str) -> TempDir {
    static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    TempDir(std::env::temp_dir().join(format!("wink-skill-{tag}-{}-{serial}", std::process::id())))
}

/// 写一个技能包目录。
fn write_pack(dir: &Path, name: &str, references: &[(&str, &str)]) {
    std::fs::create_dir_all(dir.join("references")).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\nwhen_to_use: 写正文时\ndescription: 规则\n---\n承接上一章的钩子。\n"),
    )
    .unwrap();
    for (file_name, content) in references {
        std::fs::write(dir.join("references").join(file_name), content).unwrap();
    }
}

/// 解析：调用名合法且稳定，显式给的优先，坏内容被拒。
fn step_parsing_yields_a_stable_call_name_and_rejects_malformed_sources() {
    let pack = parse("---\nname: 章节写作\n---\n正文\n", "test").unwrap();
    assert!(pack.call_name().starts_with("skill-"), "{}", pack.call_name());
    assert_eq!(
        pack.call_name(),
        parse("---\nname: 章节写作\n---\n正文\n", "test").unwrap().call_name()
    );

    // 显式给的调用名优先。
    let pack = parse("---\nname: 章节写作\ncall_name: my-skill\n---\n正文\n", "test").unwrap();
    assert_eq!(pack.call_name(), "my-skill");

    // 坏内容被拒。
    assert!(parse("没有 frontmatter", "test").is_err());
    assert!(parse("---\nname: A\n没有结束标记", "test").is_err());

    // 来源跟着包走：导出与升级时用它说明这个技能从哪来。
    let pack: Pack = parse("---\nname: A\n---\n正文\n", "本地目录").unwrap();
    assert_eq!(pack.skill_source, "本地目录");
}
/// 从目录读入技能包，连附件一起读；没有 `SKILL.md` 报错；超过 1 MB 的附件被拒。
fn step_a_directory_is_read_with_its_references() {
    let dir = temp_dir("read");
    write_pack(&dir.0, "章节写作", &[("density.md", "300 字一个爽点")]);

    let pack = from_dir(&dir.0).unwrap();
    assert_eq!(pack.pack.skill_meta.skill_name, "章节写作");
    assert_eq!(pack.references.len(), 1);
    assert_eq!(pack.references[0].0, "density.md");
    assert_eq!(pack.references[0].1, "300 字一个爽点");

    // 没有 SKILL.md。
    let empty = temp_dir("missing");
    std::fs::create_dir_all(&empty.0).unwrap();
    assert!(from_dir(&empty.0).is_err());

    // 超过 1 MB 的附件。
    let oversized = temp_dir("oversized");
    let big = "甲".repeat(1024 * 1024 + 1);
    write_pack(&oversized.0, "章节写作", &[("big.md", &big)]);
    assert!(from_dir(&oversized.0).is_err());
}
/// 安装：调用名冲突时报错，同意覆盖才替换。
fn step_install_reports_conflicts_and_overwrites_on_request() {
    let fixture = Fixture::new();
    let pack = parse("---\nname: 章节写作\ncall_name: chapter-writing\n---\n第一版\n", "test").unwrap();
    let installed = install(&fixture.db, pack.clone(), false).unwrap();
    assert!(!installed.replaced);

    // 同名再装一次：默认拒绝。
    assert!(install(&fixture.db, pack.clone(), false).is_err());

    let replaced = install(&fixture.db, pack, true).unwrap();
    assert!(replaced.replaced);
    assert_eq!(replaced.skill.skill_body, "第一版");
}
/// 导出再读回来，内容一致。
fn step_export_writes_a_directory_that_reads_back_identically() {
    let fixture = Fixture::new();
    let pack = parse(
        "---\nname: 章节写作\ncall_name: chapter-writing\n---\n正文规则。\n",
        "test",
    )
    .unwrap();
    let installed = install(&fixture.db, pack, true).unwrap();

    let dir = temp_dir("export");
    let target = dir.0.join("out");
    export_to_dir(&installed.skill, &target).unwrap();
    let back = from_dir(&target).unwrap();
    assert_eq!(back.pack.skill_body, installed.skill.skill_body);
    assert_eq!(back.call_name(), installed.skill.call_name);
    assert_eq!(back.references.len(), installed.skill.skill_references.len());

    // 导出不会写到目标目录之外：附件文件名里的路径成分被清洗掉。
    let mut skill = wink_core::ai::Skill {
        id: 0,
        call_name: "chapter-writing".to_owned(),
        skill_name: "章节写作".to_owned(),
        when_to_use: "写正文时".to_owned(),
        skill_description: String::new(),
        skill_category: String::new(),
        skill_body: "正文".to_owned(),
        skill_references: vec![],
        is_enabled: true,
        is_builtin: false,
        skill_version: 1,
        is_revoked: false,
        skill_source: String::new(),
        created_at: 0,
        created_by: String::new(),
        updated_at: 0,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    };
    // 附件路径里带上级目录与特殊字符。
    skill.skill_references = vec![wink_core::ai::SkillReference {
        id: 0,
        skill_id: 0,
        reference_path: "../../etc/passwd".to_owned(),
        reference_kind: wink_core::ai::ReferenceKind::Text,
        reference_content: "x".to_owned(),
        reference_size: 1,
    }];

    let dir = temp_dir("escape");
    let target = dir.0.join("out");
    export_to_dir(&skill, &target).unwrap();

    // 目标目录之外没有多出文件。
    assert!(!dir.0.join("etc").exists());
    assert!(!target.parent().unwrap().join("passwd").exists());
    let written: Vec<String> = std::fs::read_dir(target.join("references"))
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.file_name().to_string_lossy().into_owned()))
        .collect();
    assert_eq!(written.len(), 1);
    assert!(!written[0].contains(".."), "{written:?}");
    assert!(!written[0].contains('/'), "{written:?}");
    // 只有文本类的附件名算数。
    assert!(is_reference_name("rules.md"));
    assert!(is_reference_name("rules.MARKDOWN"));
    assert!(is_reference_name("notes.txt"));
    assert!(is_reference_name("data.json"));
    assert!(is_reference_name("config.yaml"));
    assert!(is_reference_name("table.csv"));
    assert!(is_reference_name("doc.xml"));
    assert!(!is_reference_name("image.png"));
    assert!(!is_reference_name("binary.exe"));
}
/// 各个 Git 托管站点都能解析出地址。
fn step_git_urls_are_parsed_for_every_supported_host() {
    for (url, host) in [
        ("https://github.com/owner/repo", GitHost::GitHub),
        ("https://gitlab.com/owner/repo", GitHost::GitLab),
        ("https://gitee.com/owner/repo", GitHost::Gitee),
        ("https://gitcode.com/owner/repo", GitHost::GitCode),
    ] {
        let location = GitLocation::parse(url).unwrap();
        assert_eq!(location.host, host, "{url}");
        assert_eq!(location.repo, "owner/repo", "{url}");
        assert_eq!(location.reference, "HEAD", "{url}");
    }

    // 带分支的写法。
    let location = GitLocation::parse("https://github.com/owner/repo/tree/main").unwrap();
    assert_eq!(location.reference, "main");

    // 带 `.git` 后缀也行。
    let location = GitLocation::parse("https://github.com/owner/repo.git").unwrap();
    assert_eq!(location.repo, "owner/repo");

    // 认不出的地址被拒。
    assert!(GitLocation::parse("https://example.com/owner/repo").is_err());
    assert!(GitLocation::parse("不是地址").is_err());
    assert!(GitLocation::parse("https://github.com/owner").is_err());
}
/// 技能包导入导出：解析、目录读取、安装冲突、导出回读与路径清洗、Git 地址解析。
#[test]
fn skill_pack_import_export_and_git_locations_flow() {
    step_parsing_yields_a_stable_call_name_and_rejects_malformed_sources();
    step_a_directory_is_read_with_its_references();
    step_install_reports_conflicts_and_overwrites_on_request();
    step_export_writes_a_directory_that_reads_back_identically();
    step_git_urls_are_parsed_for_every_supported_host();
}
