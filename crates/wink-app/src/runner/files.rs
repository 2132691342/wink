//! 本地文件工作：导入 TXT、导入技能包、导出作品。
//!
//! 这些活儿不联网，但会读写大文件、逐章建库，放在界面线程上会让窗口假死，
//! 所以和模型调用一样挪到后台线程，做完再把结果送回界面。

use std::path::Path;

use wink_store::Store;

use super::{JobError, JobResult, JobResultOf, deliver};

/// 导入一个 TXT 文件为新作品。
pub(super) fn import_txt(store: &Store, path: &Path) -> JobResultOf<()> {
    let summary = crate::library::import_txt(store, path).map_err(JobError::NotFound)?;
    deliver(JobResult::Imported { summary });
    Ok(())
}

/// 从 Git 仓库导入技能包，装进作品 `work`。
pub(super) fn import_skill_git(store: &Store, work: wink_core::Id, repo: &str, subdir: &str) -> JobResultOf<()> {
    let pack = wink_agent::skills::from_git(repo, subdir)?;
    install_skill(store, work, pack)
}

/// 从本地目录导入技能包，装进作品 `work`。
pub(super) fn import_skill_dir(store: &Store, work: wink_core::Id, path: &Path) -> JobResultOf<()> {
    let pack = wink_agent::skills::from_dir(path)?;
    install_skill(store, work, pack)
}

/// 把一个技能包装进作品库，并把结果送回界面。
fn install_skill(store: &Store, work: wink_core::Id, pack: wink_agent::skills::Pack) -> JobResultOf<()> {
    let db = store.open_work(work)?;
    let installed = wink_agent::skills::install(&db, pack, true)?;
    deliver(JobResult::SkillImported {
        skill_name: installed.skill.skill_name.clone(),
        call_name: installed.skill.call_name.clone(),
        replaced: installed.replaced,
    });
    Ok(())
}

/// 按给定的选项把作品导出到 `path`。
pub(super) fn export(
    store: &Store,
    work: wink_core::Id,
    path: &Path,
    options: &wink_store::work::ExportOptions,
) -> JobResultOf<()> {
    let db = store.open_work(work)?;
    let (note, error) = match db.export(options) {
        Ok(result) => match std::fs::write(path, &result.export_text) {
            Ok(()) => (
                format!(
                    "已导出 {} 章、{} 字到 {}",
                    result.chapter_count,
                    result.word_count,
                    path.display()
                ),
                false,
            ),
            Err(error) => (format!("写入失败：{error}"), true),
        },
        Err(error) => (format!("导出失败：{error}"), true),
    };
    deliver(JobResult::Exported { note, error });
    Ok(())
}
