//! 技能包的导入与导出：本地目录、Markdown 文件、Git 仓库。
//! 技能包是一个目录，入口是 `SKILL.md`，附件在 `references/` 下（只收 `.md`、`.txt`、`.json`、`.yaml`、`.csv`、`.xml`）。
//! 导入前会检查 frontmatter 能否解析、调用名是否合法、附件是否在 `references/` 下。

use std::path::{Path, PathBuf};

use wink_core::ai::{ReferenceKind, Skill, SkillReference};
use wink_core::skill::SkillPack;
use wink_core::{now_ms, skill as skill_file};
use wink_store::WorkDb;

use crate::{Error, Result};

/// 一个待导入的技能包（还没写进作品库）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    /// 解析后的 `SKILL.md`。
    pub pack: SkillPack,
    /// 附件：（路径，内容）。
    pub references: Vec<(String, String)>,
    /// 来源说明（内置、本地路径、仓库地址）。
    pub source: String,
}

impl Pack {
    /// 调用名：优先用 frontmatter 里的，否则由名称生成。
    pub fn call_name(&self) -> String {
        skill_file::call_name(
            &self.pack.skill_meta.skill_name,
            self.pack.skill_meta.call_name.as_deref(),
        )
    }

    /// 变成可安装的技能。
    pub fn into_skill(self) -> Skill {
        let now = now_ms();
        let call_name = self.call_name();
        let references = self
            .references
            .into_iter()
            .map(|(path, content)| SkillReference {
                id: 0,
                skill_id: 0,
                reference_kind: ReferenceKind::from_extension(&path).unwrap_or(ReferenceKind::Markdown),
                reference_size: content.len() as i64,
                reference_path: path,
                reference_content: content,
            })
            .collect();
        Skill {
            id: 0,
            call_name,
            skill_name: self.pack.skill_meta.skill_name,
            when_to_use: self.pack.skill_meta.when_to_use,
            skill_description: self.pack.skill_meta.skill_description,
            skill_category: self.pack.skill_meta.skill_category,
            skill_body: self.pack.skill_body,
            skill_references: references,
            is_enabled: true,
            is_builtin: false,
            skill_version: self.pack.skill_meta.skill_version.unwrap_or(1),
            is_revoked: false,
            skill_source: self.source,
            created_at: now,
            created_by: String::new(),
            updated_at: now,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        }
    }
}

/// 安装的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// 安装后的技能。
    pub skill: Skill,
    /// 调用名是否原本就存在（覆盖安装）。
    pub replaced: bool,
}

/// 附件允许的扩展名。
pub const REFERENCE_EXTENSIONS: &[&str] = &["md", "markdown", "txt", "json", "yaml", "yml", "csv", "xml"];

/// 附件大小的上限（字节）。
pub const MAX_REFERENCE_BYTES: u64 = 1024 * 1024;

/// 从 `SKILL.md` 的内容解析技能包（不带附件）。
/// # Errors
/// frontmatter 无法解析。
pub fn parse(source: &str, origin: &str) -> Result<Pack> {
    let pack = skill_file::parse(source).map_err(Error::Core)?;
    Ok(Pack {
        pack,
        references: Vec::new(),
        source: origin.to_owned(),
    })
}

/// 从一个目录读入技能包。
/// # Errors
/// 目录里没有 `SKILL.md`、它无法解析，或附件无法读取。
pub fn from_dir(dir: &Path) -> Result<Pack> {
    let entry = dir.join("SKILL.md");
    let source = std::fs::read_to_string(&entry).map_err(|error| {
        Error::Io(std::io::Error::new(
            error.kind(),
            format!("{}：{error}", entry.display()),
        ))
    })?;
    let mut pack = parse(&source, &dir.display().to_string())?;
    let references_dir = dir.join("references");
    if references_dir.is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&references_dir)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file())
            .collect();
        files.sort();
        for path in files {
            let Some(file_name) = path.file_name().and_then(|file_name| file_name.to_str()) else {
                continue;
            };
            if !is_reference_name(file_name) {
                continue;
            }
            if path.metadata()?.len() > MAX_REFERENCE_BYTES {
                return Err(Error::Format(format!("附件 {file_name} 超过 1 MB")));
            }
            pack.references
                .push((file_name.to_owned(), std::fs::read_to_string(&path)?));
        }
    }
    Ok(pack)
}

/// 从 Git 仓库导入技能包。`repo` 是仓库地址，`subdir` 是技能包在仓库里的子目录（可为空）。只读公开仓库。
/// # Errors
/// 仓库地址无法识别、网络失败，或仓库里找不到 `SKILL.md`。
pub fn from_git(repo: &str, subdir: &str) -> Result<Pack> {
    let location = GitLocation::parse(repo)?;
    let root = subdir.trim_matches('/');
    let skill_path = if root.is_empty() {
        "SKILL.md".to_owned()
    } else {
        format!("{root}/SKILL.md")
    };
    let source = location.fetch(&skill_path)?;
    let mut pack = parse(
        &source,
        &format!(
            "{repo}{}",
            if root.is_empty() {
                String::new()
            } else {
                format!("/{root}")
            }
        ),
    )?;
    for path in location.list(&format!("{root}/references"))? {
        let Some(file_name) = path.rsplit('/').next() else {
            continue;
        };
        if !is_reference_name(file_name) {
            continue;
        }
        let content = location.fetch(&path)?;
        if content.len() as u64 > MAX_REFERENCE_BYTES {
            return Err(Error::Format(format!("附件 {file_name} 超过 1 MB")));
        }
        pack.references.push((file_name.to_owned(), content));
    }
    pack.references.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(pack)
}

/// 把技能包安装进作品库。`overwrite` 为假且调用名已被占用时返回错误。
/// # Errors
/// 调用名冲突，或写入作品库失败。
pub fn install(db: &WorkDb, pack: Pack, overwrite: bool) -> Result<Installed> {
    let skill = pack.into_skill();
    let (skill, replaced) = db.install_skill(&skill, overwrite)?;
    Ok(Installed { skill, replaced })
}

/// 把作品库里的技能导出到一个目录。
/// # Errors
/// 目录无法创建，或文件写入失败。
pub fn export_to_dir(skill: &Skill, dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let pack = SkillPack {
        skill_meta: wink_core::skill::SkillMeta {
            skill_name: skill.skill_name.clone(),
            call_name: Some(skill.call_name.clone()),
            when_to_use: skill.when_to_use.clone(),
            skill_description: skill.skill_description.clone(),
            skill_category: skill.skill_category.clone(),
            skill_version: Some(skill.skill_version),
        },
        skill_body: skill.skill_body.clone(),
    };
    let entry = dir.join("SKILL.md");
    std::fs::write(&entry, skill_file::render(&pack))?;
    if !skill.skill_references.is_empty() {
        let references = dir.join("references");
        std::fs::create_dir_all(&references)?;
        for reference in &skill.skill_references {
            let file_name = safe_name(&reference.reference_path);
            std::fs::write(references.join(file_name), &reference.reference_content)?;
        }
    }
    Ok(entry)
}

/// 文件名是否是允许的附件。
pub fn is_reference_name(file_name: &str) -> bool {
    file_name
        .rsplit_once('.')
        .is_some_and(|(_, ext)| REFERENCE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// 去掉路径里的目录部分，只留文件名（防止写出到目录之外）。
fn safe_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|file_name| !file_name.is_empty())
        .unwrap_or("reference.md")
        .to_owned()
}

/// 一个 Git 托管站上的仓库位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitLocation {
    /// 站点：`github` / `gitlab` / `gitee` / `gitcode`。
    pub host: GitHost,
    /// 仓库所有者与名字，如 `owner/name`。
    pub repo: String,
    /// 分支或标签。
    pub reference: String,
}

impl GitLocation {
    /// 解析仓库地址。支持 `https://github.com/owner/name`、`.../tree/main/skills/x` 以及末尾带 `.git` 的写法。
    /// # Errors
    /// 不是受支持的仓库地址。
    pub fn parse(url: &str) -> Result<GitLocation> {
        let trimmed = url.trim().trim_end_matches('/');
        let without_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed);
        let mut parts = without_scheme.split('/');
        let host = match parts.next().unwrap_or_default().to_ascii_lowercase().as_str() {
            "github.com" | "www.github.com" => GitHost::GitHub,
            "gitlab.com" | "www.gitlab.com" => GitHost::GitLab,
            "gitee.com" | "www.gitee.com" => GitHost::Gitee,
            "gitcode.com" | "www.gitcode.com" => GitHost::GitCode,
            other => return Err(Error::Format(format!("不支持的代码托管站：{other}"))),
        };
        let owner = parts.next().filter(|part| !part.is_empty());
        let repo_name = parts.next().filter(|part| !part.is_empty());
        let (Some(owner), Some(repo_name)) = (owner, repo_name) else {
            return Err(Error::Format("仓库地址应形如 https://github.com/owner/name".to_owned()));
        };
        let repo_name = repo_name.strip_suffix(".git").unwrap_or(repo_name);
        let mut reference = "HEAD".to_owned();
        if parts.next() == Some("tree")
            && let Some(branch) = parts.next().filter(|part| !part.is_empty())
        {
            reference = branch.to_owned();
        }
        Ok(GitLocation {
            host,
            repo: format!("{owner}/{repo_name}"),
            reference,
        })
    }

    /// 读取仓库里 `path` 的文本内容。
    /// # Errors
    /// 网络失败、文件不存在，或响应不是文本。
    pub fn fetch(&self, path: &str) -> Result<String> {
        let url = self.raw_url(path);
        let mut response = http_get(&url)?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_REFERENCE_BYTES)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|error| Error::Format(format!("读取 {url} 失败：{error}")))?;
        if !(200..300).contains(&status) {
            return Err(Error::Format(format!("{url} 返回 {status}")));
        }
        Ok(text)
    }

    /// 列出仓库里 `dir` 目录下的文件路径（只列一层）。
    /// # Errors
    /// 网络失败，或响应无法解析。
    pub fn list(&self, dir: &str) -> Result<Vec<String>> {
        let dir = dir.trim_matches('/');
        if dir.is_empty() {
            return Ok(Vec::new());
        }
        let (url, tree) = match self.host {
            GitHost::GitHub => (
                format!(
                    "https://api.github.com/repos/{}/contents/{dir}?ref={}",
                    self.repo, self.reference
                ),
                false,
            ),
            GitHost::GitLab => (
                format!(
                    "https://gitlab.com/api/v4/projects/{}/repository/tree?path={dir}&ref={}&per_page=100",
                    encode(&self.repo),
                    self.reference
                ),
                true,
            ),
            GitHost::Gitee => (
                format!(
                    "https://gitee.com/api/v5/repos/{}/contents/{dir}?ref={}",
                    self.repo, self.reference
                ),
                false,
            ),
            GitHost::GitCode => (
                format!(
                    "https://api.gitcode.com/api/v5/repos/{}/contents/{dir}?ref={}",
                    self.repo, self.reference
                ),
                false,
            ),
        };
        let mut response = http_get(&url)?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(4 * 1024 * 1024)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|error| Error::Format(format!("读取 {url} 失败：{error}")))?;
        if status == 404 {
            // 仓库里没有 references 目录：技能没有附件。
            return Ok(Vec::new());
        }
        if !(200..300).contains(&status) {
            return Err(Error::Format(format!("{url} 返回 {status}")));
        }
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| Error::Format(format!("{url} 的响应无法解析：{error}")))?;
        let items = value
            .as_array()
            .ok_or_else(|| Error::Format(format!("{url} 的响应不是列表")))?;
        Ok(items
            .iter()
            .filter(|item| {
                let kind = item.get("type").and_then(serde_json::Value::as_str);
                if tree {
                    kind == Some("blob")
                } else {
                    kind == Some("file")
                }
            })
            .filter_map(|item| item.get("path").and_then(serde_json::Value::as_str).map(str::to_owned))
            .collect())
    }

    /// 文件的原始内容地址。
    pub fn raw_url(&self, path: &str) -> String {
        let path = path.trim_start_matches('/');
        match self.host {
            GitHost::GitHub => format!(
                "https://raw.githubusercontent.com/{}/{}/{path}",
                self.repo, self.reference
            ),
            GitHost::GitLab => {
                format!("https://gitlab.com/{}/-/raw/{}/{path}", self.repo, self.reference)
            }
            GitHost::Gitee => format!("https://gitee.com/{}/raw/{}/{path}", self.repo, self.reference),
            GitHost::GitCode => format!("https://raw.gitcode.com/{}/{}/{path}", self.repo, self.reference),
        }
    }
}

/// 受支持的代码托管站。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitHost {
    /// GitHub。
    GitHub,
    /// GitLab。
    GitLab,
    /// Gitee。
    Gitee,
    /// `GitCode`。
    GitCode,
}

fn http_get(url: &str) -> Result<ureq::http::Response<ureq::Body>> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_body(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("wink/", env!("CARGO_PKG_VERSION")))
        .build();
    ureq::Agent::new_with_config(agent)
        .get(url)
        .header("Accept", "application/json, text/plain, */*")
        .call()
        .map_err(|error| Error::Format(format!("请求 {url} 失败：{error}")))
}

/// 百分号编码（只编码路径与查询里需要转义的字符）。
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wink_store::{Paths, Store};

    const SKILL: &str = "---\nname: 我的技能\nwhen_to_use: 写打斗时\ndescription: 打斗场面的写法。\nmetadata:\n  category: 场面\n---\n# 我的技能\n\n先写环境。\n";

    fn temp_dir(tag: &str) -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!("wink-skills-{tag}-{}-{serial}", std::process::id()))
    }

    fn work_db(root: &Path) -> (Store, WorkDb) {
        let store = Store::open(Paths::new(root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        (store, db)
    }

    #[test]
    fn a_pack_gets_an_ascii_call_name_from_its_name() {
        let pack = parse(SKILL, "test").unwrap();
        assert!(pack.call_name().starts_with("skill-"));
        assert_eq!(pack.pack.skill_meta.skill_category, "场面");
        let skill = pack.into_skill();
        assert_eq!(skill.skill_name, "我的技能");
        assert_eq!(skill.when_to_use, "写打斗时");
        assert!(!skill.is_builtin);
        assert_eq!(skill.skill_source, "test");
        assert_eq!(skill.skill_version, 1);
    }

    #[test]
    fn an_explicit_call_name_is_kept() {
        let source = "---\nname: 我的技能\ncall_name: my-fight\n---\n正文";
        assert_eq!(parse(source, "test").unwrap().call_name(), "my-fight");
    }

    #[test]
    fn malformed_sources_are_rejected() {
        assert!(parse("没有 frontmatter", "test").is_err());
        assert!(parse("---\ndescription: 没有名字\n---\n", "test").is_err());
    }

    #[test]
    fn a_directory_is_read_with_its_references() {
        let dir = temp_dir("dir");
        std::fs::create_dir_all(dir.join("references")).unwrap();
        std::fs::write(dir.join("SKILL.md"), SKILL).unwrap();
        std::fs::write(dir.join("references/poses.md"), "先写站位。").unwrap();
        std::fs::write(dir.join("references/data.json"), "{}").unwrap();
        std::fs::write(dir.join("references/image.png"), [0u8, 1, 2]).unwrap();
        std::fs::write(dir.join("notes.md"), "不在 references 下，不收").unwrap();

        let pack = from_dir(&dir).unwrap();
        let file_names: Vec<&str> = pack
            .references
            .iter()
            .map(|(file_name, _)| file_name.as_str())
            .collect();
        assert_eq!(file_names, ["data.json", "poses.md"]);
        assert_eq!(pack.references[1].1, "先写站位。");

        let skill = pack.into_skill();
        assert_eq!(skill.skill_references[0].reference_kind, ReferenceKind::Json);
        assert_eq!(skill.skill_references[1].reference_kind, ReferenceKind::Markdown);
        assert_eq!(skill.skill_references[1].reference_size, "先写站位。".len() as i64);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_directory_without_a_skill_file_is_an_error() {
        let dir = temp_dir("empty");
        std::fs::create_dir_all(&dir).unwrap();
        let error = from_dir(&dir).unwrap_err();
        assert!(matches!(error, Error::Io(_)), "{error:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_oversized_reference_is_rejected() {
        let dir = temp_dir("big");
        std::fs::create_dir_all(dir.join("references")).unwrap();
        std::fs::write(dir.join("SKILL.md"), SKILL).unwrap();
        std::fs::write(
            dir.join("references/big.md"),
            vec![b'x'; MAX_REFERENCE_BYTES as usize + 1],
        )
        .unwrap();
        let error = from_dir(&dir).unwrap_err();
        assert!(
            matches!(&error, Error::Format(reason) if reason.contains("1 MB")),
            "{error:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn install_reports_conflicts_and_overwrites_on_request() {
        let root = temp_dir("install");
        let (store, db) = work_db(&root);
        let first = install(&db, parse(SKILL, "test").unwrap(), false).unwrap();
        assert!(!first.replaced);
        assert!(install(&db, parse(SKILL, "test").unwrap(), false).is_err());
        let second = install(&db, parse(SKILL, "test").unwrap(), true).unwrap();
        assert!(second.replaced);
        assert_eq!(second.skill.id, first.skill.id);
        assert_eq!(second.skill.skill_version, 2);
        assert_eq!(db.skills().unwrap().len(), 1);
        drop(db);
        drop(store);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn export_writes_a_directory_that_reads_back_identically() {
        let root = temp_dir("export");
        let dir = root.join("pack");
        std::fs::create_dir_all(dir.join("references")).unwrap();
        std::fs::write(dir.join("SKILL.md"), SKILL).unwrap();
        std::fs::write(dir.join("references/poses.md"), "先写站位。").unwrap();
        let (store, db) = work_db(&root);
        let installed = install(&db, from_dir(&dir).unwrap(), false).unwrap();

        let out = root.join("out");
        let entry = export_to_dir(&installed.skill, &out).unwrap();
        assert_eq!(entry, out.join("SKILL.md"));
        let text = std::fs::read_to_string(&entry).unwrap();
        assert!(text.contains("call_name: \"skill-"), "{text}");
        assert!(text.contains("version: 1"), "{text}");

        let round = from_dir(&out).unwrap();
        assert_eq!(round.pack.skill_meta.skill_name, "我的技能");
        assert_eq!(round.pack.skill_body, installed.skill.skill_body);
        assert_eq!(round.references, [("poses.md".to_owned(), "先写站位。".to_owned())]);
        drop(db);
        drop(store);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn export_never_writes_outside_the_target_directory() {
        let root = temp_dir("escape");
        let (store, db) = work_db(&root);
        let mut pack = parse(SKILL, "test").unwrap();
        pack.references.push(("../../evil.md".to_owned(), "x".to_owned()));
        let installed = install(&db, pack, false).unwrap();
        let out = root.join("out");
        export_to_dir(&installed.skill, &out).unwrap();
        assert!(out.join("references/evil.md").is_file());
        assert!(!root.join("evil.md").exists());
        drop(db);
        drop(store);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn reference_file_names_are_limited_to_text_formats() {
        for file_name in [
            "a.md",
            "b.MARKDOWN",
            "c.txt",
            "d.json",
            "e.yaml",
            "f.yml",
            "g.csv",
            "h.xml",
        ] {
            assert!(is_reference_name(file_name), "{file_name}");
        }
        for file_name in ["a.png", "b.exe", "noext", "c.md.exe", ""] {
            assert!(!is_reference_name(file_name), "{file_name}");
        }
    }

    #[test]
    fn git_urls_are_parsed_for_every_supported_host() {
        let github = GitLocation::parse("https://github.com/owner/name/").unwrap();
        assert_eq!(
            github,
            GitLocation {
                host: GitHost::GitHub,
                repo: "owner/name".to_owned(),
                reference: "HEAD".to_owned()
            }
        );
        assert_eq!(
            github.raw_url("SKILL.md"),
            "https://raw.githubusercontent.com/owner/name/HEAD/SKILL.md"
        );

        let branch = GitLocation::parse("https://github.com/owner/name/tree/main/skills").unwrap();
        assert_eq!(branch.reference, "main");
        assert_eq!(branch.repo, "owner/name");

        let gitlab = GitLocation::parse("https://gitlab.com/group/project.git").unwrap();
        assert_eq!(gitlab.host, GitHost::GitLab);
        assert_eq!(gitlab.repo, "group/project");
        assert_eq!(
            gitlab.raw_url("/a/SKILL.md"),
            "https://gitlab.com/group/project/-/raw/HEAD/a/SKILL.md"
        );

        let gitee = GitLocation::parse("http://www.gitee.com/owner/name").unwrap();
        assert_eq!(gitee.host, GitHost::Gitee);
        assert_eq!(
            gitee.raw_url("SKILL.md"),
            "https://gitee.com/owner/name/raw/HEAD/SKILL.md"
        );

        let gitcode = GitLocation::parse("https://gitcode.com/owner/name").unwrap();
        assert_eq!(gitcode.host, GitHost::GitCode);
        assert_eq!(
            gitcode.raw_url("SKILL.md"),
            "https://raw.gitcode.com/owner/name/HEAD/SKILL.md"
        );
    }

    #[test]
    fn unsupported_git_urls_are_rejected() {
        for url in [
            "https://example.com/owner/name",
            "https://github.com/owner",
            "github.com",
            "not a url",
        ] {
            assert!(GitLocation::parse(url).is_err(), "{url}");
        }
    }

    #[test]
    fn encoding_escapes_only_what_needs_it() {
        assert_eq!(encode("group/project"), "group%2Fproject");
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(encode("分支"), "%E5%88%86%E6%94%AF");
    }
}
