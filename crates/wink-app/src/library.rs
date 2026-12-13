//! 书架：作品与集合。
//!
//! 左侧是集合（全部作品、未归类、各个集合），右侧是作品卡片。

use cpui::{Align, IconName, Sizing, Ui};

use wink_core::model::{Work, WorkOrigin, WorkStatus};
use wink_core::{Id, split_list};

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::settings;
use crate::{Wink, WorkEntry};

/// 书架的状态。
pub struct Library {
    /// 全部作品，最近修改的在前。
    pub works: Vec<WorkEntry>,
    /// 全部集合。
    pub collections: Vec<wink_core::model::Collection>,
    /// 当前选中的集合；`None` 为「全部作品」。
    pub filter: Option<Id>,
    /// 状态筛选；`None` 为全部状态。
    pub status: Option<WorkStatus>,
    /// 搜索词。
    pub query: String,
    /// 正在编辑的作品；`None` 表示新建。
    pub editing: Option<Id>,
    /// 编辑对话框里的书名。
    pub title: String,
    /// 编辑对话框里的作者。
    pub author: String,
    /// 编辑对话框里的简介。
    pub synopsis: String,
    /// 编辑对话框里的分类。
    pub category: String,
    /// 编辑对话框里的标签（逗号分隔）。
    pub tags: String,
    /// 编辑对话框里的状态。
    pub edit_status: WorkStatus,
    /// 编辑对话框里的来源。
    pub edit_origin: WorkOrigin,
    /// 新建集合的名字。
    pub new_collection: String,
}

impl Library {
    /// 读出全部作品与集合。
    ///
    /// # Errors
    ///
    /// 读取全局库失败。
    pub fn load(store: &wink_store::Store) -> Result<Library, wink_store::Error> {
        let mut library = Library::empty();
        library.reload(store);
        Ok(library)
    }

    /// 空的书架（存储打不开时使用）。
    pub fn empty() -> Library {
        Library {
            works: Vec::new(),
            collections: Vec::new(),
            filter: None,
            status: None,
            query: String::new(),
            editing: None,
            title: String::new(),
            author: String::new(),
            synopsis: String::new(),
            category: String::new(),
            tags: String::new(),
            edit_status: WorkStatus::Drafting,
            edit_origin: WorkOrigin::Original,
            new_collection: String::new(),
        }
    }

    /// 重新读出全部作品与集合。
    pub fn reload(&mut self, store: &wink_store::Store) {
        let works = store.works().unwrap_or_default();
        self.works = works
            .into_iter()
            .map(|work| {
                let collections = store.collections_of(work.id).unwrap_or_default();
                WorkEntry { work, collections }
            })
            .collect();
        self.collections = store.collections().unwrap_or_default();
        if self
            .filter
            .is_some_and(|id| !self.collections.iter().any(|collection| collection.id == id))
        {
            self.filter = None;
        }
    }

    /// 符合当前筛选条件的作品。
    pub fn visible(&self) -> Vec<&WorkEntry> {
        let query = self.query.trim().to_lowercase();
        self.works
            .iter()
            .filter(|entry| match self.filter {
                // 集合标识 0 是「未归类」的哨兵：没有加入任何集合的作品。
                Some(0) => entry.collections.is_empty(),
                Some(collection) => entry.collections.contains(&collection),
                None => true,
            })
            .filter(|entry| self.status.is_none_or(|status| entry.work.work_status == status))
            .filter(|entry| {
                query.is_empty()
                    || entry.work.work_title.to_lowercase().contains(&query)
                    || entry.work.author_name.to_lowercase().contains(&query)
                    || entry
                        .work
                        .work_tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&query))
            })
            .collect()
    }

    /// 把作品 `work` 的信息读进编辑对话框。
    pub fn begin_edit(&mut self, work: Option<&Work>) {
        match work {
            Some(work) => {
                self.editing = Some(work.id);
                self.title = work.work_title.clone();
                self.author = work.author_name.clone();
                self.synopsis = work.work_synopsis.clone();
                self.category = work.work_category.clone();
                self.tags = work.work_tags.join(", ");
                self.edit_status = work.work_status;
                self.edit_origin = work.work_origin;
            }
            None => {
                self.editing = Some(0);
                self.title.clear();
                self.author.clear();
                self.synopsis.clear();
                self.category.clear();
                self.tags.clear();
                self.edit_status = WorkStatus::Drafting;
                self.edit_origin = WorkOrigin::Original;
            }
        }
    }

    /// 保存编辑对话框里的作品信息。返回保存后的作品。
    ///
    /// # Errors
    ///
    /// 写入全局库失败。
    pub fn save_edit(&mut self, store: &wink_store::Store) -> Result<Work, wink_store::Error> {
        let title = self.title.trim().to_owned();
        let author = self.author.trim().to_owned();
        let mut work = match self.editing {
            Some(id) if id > 0 => store
                .work(id)?
                .ok_or_else(|| wink_store::Error::Data(format!("作品 {id} 不存在")))?,
            _ => store.create_work(&title, &author)?,
        };
        work.work_title = title;
        work.author_name = author;
        work.work_synopsis = self.synopsis.trim().to_owned();
        work.work_category = self.category.trim().to_owned();
        work.work_tags = split_list(&self.tags);
        work.work_status = self.edit_status;
        work.work_origin = self.edit_origin;
        store.update_work(&work)?;
        self.reload(store);
        self.editing = None;
        Ok(work)
    }

    /// 画出书架。
    pub fn show(app: &mut Wink, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        ui.row().fill().items_stretch().children(|ui| {
            // 集合
            ui.column().w(220).p(12).gap(4).bg(theme.muted).children(|ui| {
                ui.sidebar_label("书架");
                let mut all: Option<Id> = None;
                if ui
                    .sidebar_item(&mut all, None, "全部作品")
                    .icon(IconName::Files)
                    .clicked()
                {
                    app.library.filter = None;
                }
                if ui
                    .sidebar_item(&mut app.library.filter, Some(0), "未归类")
                    .icon(IconName::Folder)
                    .clicked()
                {
                    app.library.filter = Some(0);
                }
                for collection in app.library.collections.clone() {
                    let id = collection.id;
                    if ui
                        .sidebar_item(&mut app.library.filter, Some(id), &collection.collection_name)
                        .icon(IconName::FolderOpen)
                        .clicked()
                    {
                        app.library.filter = Some(id);
                    }
                }
                ui.separator();
                ui.row().gap(6).children(|ui| {
                    ui.text_input(&mut app.library.new_collection)
                        .placeholder("新集合")
                        .small();
                    let empty = app.library.new_collection.trim().is_empty();
                    if button(
                        ui,
                        "collection-add",
                        ButtonSpec::new("添加").look(ButtonLook::Outline).disabled(empty),
                    ) && let Ok(collection) = app.store.create_collection(&app.library.new_collection)
                    {
                        app.library.new_collection.clear();
                        app.library.collections.push(collection);
                    }
                });
                if let Some(collection) = app
                    .library
                    .collections
                    .iter()
                    .find(|c| Some(c.id) == app.library.filter)
                    .cloned()
                    && button(
                        ui,
                        "collection-delete",
                        ButtonSpec::new("删除这个集合").look(ButtonLook::Danger),
                    )
                {
                    let _ = app.store.delete_collection(collection.id);
                    app.library.filter = None;
                    app.library.reload(&app.store);
                }
            });

            // 作品
            ui.column().fill().p(16).gap(12).children(|ui| {
                // 还没绑定模型时给一条提示：AI 用不了，但编辑器和书架照常。
                if crate::onboarding::needs_model(app) {
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .items_center()
                        .rounded_md()
                        .px(12)
                        .py(8)
                        .bg(theme.muted)
                        .children(|ui| {
                            ui.icon(IconName::Sparkle).text_color(theme.accent);
                            ui.text("还没配置模型，AI 功能暂时用不了。").text_sm();
                            ui.spacer();
                            let spec = ButtonSpec::new("去配置").look(ButtonLook::Outline);
                            if button(ui, "library-setup-model", spec) {
                                app.show_settings = true;
                                app.settings.section = settings::Section::Providers;
                                app.settings.reload(&app.store);
                            }
                        });
                }
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.heading("作品");
                    ui.text(format!("{} 部", app.library.visible().len())).muted().text_sm();
                    ui.spacer();
                    ui.text_input(&mut app.library.query)
                        .placeholder("搜索书名、作者、标签")
                        .w(260);
                    let statuses = [(None, "全部状态".to_owned())]
                        .into_iter()
                        .chain(
                            WorkStatus::ALL
                                .into_iter()
                                .map(|status| (Some(status), status.label().to_owned())),
                        )
                        .collect::<Vec<_>>();
                    ui.select(&mut app.library.status, &statuses).w(120);
                    if button(
                        ui,
                        "work-import",
                        ButtonSpec::new("导入 TXT")
                            .look(ButtonLook::Outline)
                            .icon(IconName::Upload),
                    ) {
                        ui.show_file_dialog(
                            "import",
                            cpui::FileDialog::open_files()
                                .title("导入 TXT 小说")
                                .filter("文本", &["txt", "md"]),
                        );
                    }
                    if button(ui, "work-create", ButtonSpec::new("新建作品").icon(IconName::Plus)) {
                        app.library.begin_edit(None);
                        ui.open_dialog("work");
                    }
                });

                let visible: Vec<WorkEntry> = app.library.visible().into_iter().cloned().collect();
                if visible.is_empty() {
                    let theme = ui.theme();
                    ui.column().fill().center().gap(8).children(|ui| {
                        ui.icon(IconName::Bookmark).size(36).text_color(theme.muted_foreground);
                        ui.heading("还没有作品");
                        ui.text("点「新建作品」开始，或者导入一本 TXT。").muted();
                    });
                } else {
                    let mut open = None;
                    let mut edit = None;
                    let mut delete = None;
                    ui.scroll().fill().children(|ui| {
                        ui.grid(300).gap(12).children(|ui| {
                            for entry in &visible {
                                let work = &entry.work;
                                ui.key(work.id, |ui| {
                                    let border = if work.work_status == WorkStatus::Active {
                                        theme.accent
                                    } else {
                                        theme.border
                                    };
                                    let card = ui
                                        .column()
                                        .fill()
                                        .p(14)
                                        .gap(6)
                                        .bg(theme.surface)
                                        .border(1, border)
                                        .rounded_lg();
                                    let card = card.hover(|s| s.border(1, theme.accent)).active(|s| s.bg(theme.muted));
                                    let (_, response) = card.children_with_response(|ui| {
                                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                                            ui.text(&work.work_title).font_bold().truncate().layout_priority(1.0);
                                            ui.badge(work.work_status.label()).tone(status_tone(work.work_status));
                                        });
                                        if !work.author_name.is_empty() {
                                            ui.text(&work.author_name).muted().text_sm().truncate();
                                        }
                                        if !work.work_synopsis.is_empty() {
                                            ui.text(&work.work_synopsis).text_sm().line_clamp(2);
                                        }
                                        ui.row().w_fill().gap(6).items_center().children(|ui| {
                                            ui.text(format!("{} 字", work.word_count))
                                                .muted()
                                                .text_sm()
                                                .tabular_nums(true);
                                            ui.spacer();
                                            if button(ui, "work-edit", ButtonSpec::new("编辑").look(ButtonLook::Ghost))
                                            {
                                                edit = Some(work.id);
                                            }
                                            if button(
                                                ui,
                                                "work-delete",
                                                ButtonSpec::new("删除").look(ButtonLook::Danger),
                                            ) {
                                                delete = Some(work.id);
                                            }
                                        });
                                        if !work.work_tags.is_empty() {
                                            ui.flow().gap(4).children(|ui| {
                                                for tag in &work.work_tags {
                                                    ui.badge(tag);
                                                }
                                            });
                                        }
                                    });
                                    if response.clicked() {
                                        open = Some(work.id);
                                    }
                                });
                            }
                        });
                    });
                    if let Some(id) = edit
                        && let Some(work) = app
                            .library
                            .works
                            .iter()
                            .find(|entry| entry.work.id == id)
                            .map(|entry| entry.work.clone())
                    {
                        app.library.begin_edit(Some(&work));
                        ui.open_dialog("work");
                    }
                    if let Some(id) = delete {
                        if let Err(error) = app.store.delete_work(id) {
                            app.notify(format!("删除失败：{error}"), true);
                        } else {
                            app.library.reload(&app.store);
                            app.notify("作品已删除", false);
                        }
                    }
                    if let Some(id) = open
                        && let Err(error) = app.open_work(id)
                    {
                        app.notify(format!("打开失败：{error}"), true);
                    }
                }
            });
        });
        Self::import_dialog(app, ui);
        Self::work_dialog(app, ui);
    }

    /// 作品信息对话框：新建与编辑共用。
    fn work_dialog(app: &mut Wink, ui: &mut Ui<'_>) {
        let editing = app.library.editing;
        ui.dialog("work")
            .title(if editing.is_some_and(|id| id > 0) {
                "编辑作品"
            } else {
                "新建作品"
            })
            .children(|ui| {
                ui.form().children(|ui| {
                    ui.field("书名")
                        .required()
                        .children(|ui| ui.text_input(&mut app.library.title).response());
                    ui.field("作者")
                        .children(|ui| ui.text_input(&mut app.library.author).response());
                    ui.field("分类").children(|ui| {
                        ui.text_input(&mut app.library.category)
                            .placeholder("玄幻 / 悬疑 / 都市……")
                            .response()
                    });
                    ui.field("标签").children(|ui| {
                        ui.text_input(&mut app.library.tags)
                            .placeholder("逗号分隔，如：群像, 热血")
                            .response()
                    });
                    ui.field("状态").children(|ui| {
                        let options = WorkStatus::ALL
                            .into_iter()
                            .map(|status| (status, status.label()))
                            .collect::<Vec<_>>();
                        ui.select(&mut app.library.edit_status, &options).w_fill().response()
                    });
                    ui.field("来源").children(|ui| {
                        let options = WorkOrigin::ALL
                            .into_iter()
                            .map(|origin| (origin, origin.label()))
                            .collect::<Vec<_>>();
                        ui.select(&mut app.library.edit_origin, &options).w_fill().response()
                    });
                    ui.field("简介")
                        .children(|ui| ui.textarea(&mut app.library.synopsis).max_rows(6).response());
                });
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if button(
                        ui,
                        "work-cancel",
                        ButtonSpec::new("取消").look(ButtonLook::Ghost).size(ButtonSize::Medium),
                    ) {
                        app.library.editing = None;
                        ui.close_dialog("work");
                    }
                    let spec = ButtonSpec::new("保存")
                        .size(ButtonSize::Medium)
                        .disabled(app.library.title.trim().is_empty());
                    if button(ui, "work-save", spec) {
                        match app.library.save_edit(&app.store) {
                            Ok(work) => {
                                let is_new = editing.is_some_and(|id| id == 0);
                                ui.close_dialog("work");
                                if is_new && let Err(error) = app.open_work(work.id) {
                                    app.notify(format!("打开失败：{error}"), true);
                                }
                            }
                            Err(error) => app.notify(format!("保存失败：{error}"), true),
                        }
                    }
                });
            });
    }

    /// 导入 TXT：识别卷与章，导入为新作品。
    fn import_dialog(app: &mut Wink, ui: &mut Ui<'_>) {
        if let Some(paths) = ui.file_dialog_result("import").map(<[std::path::PathBuf]>::to_vec) {
            for path in paths {
                match import_txt(&app.store, &path) {
                    Ok(summary) => {
                        let message = format!(
                            "已导入《{}》：{} 卷 {} 章，{} 字",
                            summary.title, summary.volumes, summary.chapters, summary.words
                        );
                        match app.open_work(summary.work) {
                            Ok(()) => {
                                app.notify(message, false);
                                app.library.reload(&app.store);
                            }
                            Err(error) => app.notify(format!("打开失败：{error}"), true),
                        }
                    }
                    Err(error) => app.notify(format!("导入失败：{error}"), true),
                }
            }
        }
    }
}

fn status_tone(status: WorkStatus) -> cpui::Tone {
    match status {
        WorkStatus::Active => cpui::Tone::Success,
        WorkStatus::Completed => cpui::Tone::Accent,
        WorkStatus::Abandoned => cpui::Tone::Warning,
        WorkStatus::Archived => cpui::Tone::Neutral,
        WorkStatus::Drafting => cpui::Tone::Neutral,
    }
}

/// 一次 TXT 导入的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    /// 新建的作品。
    pub work: Id,
    /// 书名（取自文件名）。
    pub title: String,
    /// 卷数。
    pub volumes: usize,
    /// 章数。
    pub chapters: usize,
    /// 正文字数。
    pub words: usize,
}

/// 把一个 TXT 文件按「第 N 卷 / 第 N 章」导入为新作品。
///
/// 标题行以「第」开头、含「卷 / 部 / 篇」或「章 / 回 / 节」且不超过 40 个字的行；
/// 第一个标题之前的内容归入「序章」。文件不是 UTF-8 时按有损方式解码。
///
/// # Errors
///
/// 文件无法读取，或写入作品库失败。
pub fn import_txt(store: &wink_store::Store, path: &std::path::Path) -> Result<ImportSummary, String> {
    use wink_core::model::ChapterKind;

    let bytes = std::fs::read(path).map_err(|error| format!("{}：{error}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes)
        .into_owned()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let title = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("导入的作品")
        .to_owned();
    let work = store.create_work(&title, "").map_err(|error| error.to_string())?;
    let db = store.open_work(work.id).map_err(|error| error.to_string())?;

    let mut volume: Option<Id> = None;
    let mut volumes = 0usize;
    let mut chapters = 0usize;
    let mut words = 0usize;
    let mut current: Option<(String, String)> = None;

    let flush = |current: &mut Option<(String, String)>,
                 volume: Option<Id>,
                 chapters: &mut usize,
                 words: &mut usize|
     -> Result<(), String> {
        let Some((title, body)) = current.take() else {
            return Ok(());
        };
        let mut chapter = db
            .create_chapter(volume, ChapterKind::Chapter, &title, None)
            .map_err(|error| error.to_string())?;
        // 段落之间的空行保留，结尾的空行去掉。
        chapter.chapter_content = body.trim_end().to_owned();
        db.update_chapter(&chapter).map_err(|error| error.to_string())?;
        *chapters += 1;
        *words += wink_core::text::stats(&chapter.chapter_content).words();
        Ok(())
    };

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if let Some((_, body)) = &mut current {
                body.push('\n');
            }
            continue;
        }
        if trimmed.chars().count() <= 40 && is_heading(trimmed, &["卷", "部", "篇"]) {
            flush(&mut current, volume, &mut chapters, &mut words)?;
            let created = db
                .create_chapter(None, ChapterKind::Volume, trimmed, None)
                .map_err(|error| error.to_string())?;
            volume = Some(created.id);
            volumes += 1;
            continue;
        }
        if trimmed.chars().count() <= 40 && is_heading(trimmed, &["章", "回", "节"]) {
            flush(&mut current, volume, &mut chapters, &mut words)?;
            current = Some((trimmed.to_owned(), String::new()));
            continue;
        }
        match &mut current {
            Some((_, body)) => {
                body.push_str(trimmed);
                body.push('\n');
            }
            None => current = Some(("序章".to_owned(), format!("{trimmed}\n"))),
        }
    }
    flush(&mut current, volume, &mut chapters, &mut words)?;
    store.refresh_word_count(work.id).map_err(|error| error.to_string())?;
    Ok(ImportSummary {
        work: work.id,
        title,
        volumes,
        chapters,
        words,
    })
}

/// 这一行是否是章节或卷的标题：`第…章`、`第…卷` 等。
fn is_heading(line: &str, suffixes: &[&str]) -> bool {
    line.starts_with('第') && suffixes.iter().any(|suffix| line.contains(suffix))
}

/// 让未使用的导入保持可见。
#[allow(dead_code)]
fn _assert(_: Align, _: Sizing) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_are_recognised_by_prefix_and_suffix() {
        assert!(is_heading("第一章 下山", &["章"]));
        assert!(is_heading("第十二回 夜雨", &["回"]));
        assert!(is_heading("第一卷 少年游", &["卷", "部", "篇"]));
        assert!(!is_heading("他走进了第一章里描述的地方", &["章"]));
        assert!(!is_heading("序章", &["章"]));
        assert!(!is_heading("第 3 年", &["章"]));
    }

    #[test]
    fn a_library_starts_empty_and_filters_by_status_and_query() {
        let mut library = Library::empty();
        let entry = |id: Id, title: &str, status: WorkStatus, collections: Vec<Id>| WorkEntry {
            work: Work {
                id,
                work_title: title.to_owned(),
                author_name: "作者".to_owned(),
                work_synopsis: String::new(),
                work_status: status,
                work_origin: WorkOrigin::Original,
                work_category: String::new(),
                work_tags: vec!["玄幻".to_owned()],
                cover_path: None,
                word_count: 0,
                created_at: 0,
                created_by: String::new(),
                updated_at: 0,
                updated_by: String::new(),
                deleted_at: None,
                remark: String::new(),
            },
            collections,
        };
        library.works = vec![
            entry(1, "剑与回响", WorkStatus::Active, vec![7]),
            entry(2, "雨夜", WorkStatus::Completed, vec![]),
        ];
        assert_eq!(library.visible().len(), 2);
        library.filter = Some(7);
        assert_eq!(library.visible().len(), 1);
        library.filter = Some(0);
        assert_eq!(library.visible().len(), 1, "集合 0 表示未归类");
        assert_eq!(library.visible()[0].work.work_title, "雨夜");
        library.filter = None;
        library.status = Some(WorkStatus::Completed);
        assert_eq!(library.visible().len(), 1);
        library.status = None;
        library.query = "回响".to_owned();
        assert_eq!(library.visible().len(), 1);
        library.query = "玄幻".to_owned();
        assert_eq!(library.visible().len(), 2);
        library.query = "不存在".to_owned();
        assert!(library.visible().is_empty());
    }

    #[test]
    fn a_txt_file_is_split_into_volumes_and_chapters() {
        let root = std::env::temp_dir().join(format!("wink-import-test-{}", std::process::id()));
        let store = wink_store::Store::open(wink_store::Paths::new(&root)).unwrap();
        let file = root.join("剑与回响.txt");
        std::fs::write(
            &file,
            "楔子\n\n第一卷 少年游\n第一章 下山\n他背着断剑下山。\n\n第二章 夜雨\n雨下了三天。\n\n\
             第一回 旧事\n很久以前。\n第二卷 江湖远\n第三章 重逢\n她还在。\n",
        )
        .unwrap();
        let summary = import_txt(&store, &file).unwrap();
        assert_eq!(summary.title, "剑与回响");
        assert_eq!(summary.volumes, 2);
        assert_eq!(summary.chapters, 5, "楔子、三章、一回");
        // 标题行不计：楔子 2 字，三章正文 7、5、3 字，「第一回 旧事」正文 4 字。
        assert_eq!(summary.words, 2 + 7 + 5 + 4 + 3);

        let db = store.open_work(summary.work).unwrap();
        let chapters = db.chapters().unwrap();
        // 章节树按父节点与序号排列：顶层节点在前（序章、第一卷、第二卷），卷里的章随后。
        let titles: Vec<&str> = chapters.iter().map(|chapter| chapter.chapter_title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "序章",
                "第一卷 少年游",
                "第二卷 江湖远",
                "第一章 下山",
                "第二章 夜雨",
                "第一回 旧事",
                "第三章 重逢"
            ]
        );
        let index = |title: &str| {
            chapters
                .iter()
                .position(|chapter| chapter.chapter_title == title)
                .expect(title)
        };
        assert_eq!(chapters[index("序章")].chapter_content, "楔子");
        assert_eq!(chapters[index("第一章 下山")].chapter_content, "他背着断剑下山。");
        assert_eq!(
            chapters[index("第一章 下山")].parent_id,
            Some(chapters[index("第一卷 少年游")].id)
        );
        assert_eq!(
            chapters[index("第一回 旧事")].parent_id,
            Some(chapters[index("第一卷 少年游")].id)
        );
        assert_eq!(
            chapters[index("第三章 重逢")].parent_id,
            Some(chapters[index("第二卷 江湖远")].id)
        );
        assert_eq!(
            store.work(summary.work).unwrap().unwrap().word_count as usize,
            summary.words
        );

        assert!(import_txt(&store, &root.join("不存在.txt")).is_err());
        drop(db);
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_long_line_mentioning_a_chapter_is_not_a_heading() {
        let root = std::env::temp_dir().join(format!("wink-import-long-{}", std::process::id()));
        let store = wink_store::Store::open(wink_store::Paths::new(&root)).unwrap();
        let file = root.join("长句.txt");
        let long = format!("他说他读过{}", "很长的一章".repeat(20));
        std::fs::write(&file, format!("{long}\n")).unwrap();
        let summary = import_txt(&store, &file).unwrap();
        assert_eq!(summary.volumes, 0);
        assert_eq!(summary.chapters, 1);
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn editing_fills_the_form_from_the_work_or_blanks_it() {
        let mut library = Library::empty();
        let work = Work {
            id: 3,
            work_title: "剑与回响".to_owned(),
            author_name: "某人".to_owned(),
            work_synopsis: "简介".to_owned(),
            work_status: WorkStatus::Active,
            work_origin: WorkOrigin::Fanwork,
            work_category: "玄幻".to_owned(),
            work_tags: vec!["群像".to_owned(), "热血".to_owned()],
            cover_path: None,
            word_count: 100,
            created_at: 0,
            created_by: String::new(),
            updated_at: 0,
            updated_by: String::new(),
            deleted_at: None,
            remark: String::new(),
        };
        library.begin_edit(Some(&work));
        assert_eq!(library.editing, Some(3));
        assert_eq!(library.tags, "群像, 热血");
        assert_eq!(library.edit_status, WorkStatus::Active);
        library.begin_edit(None);
        assert_eq!(library.editing, Some(0));
        assert!(library.title.is_empty());
        assert_eq!(library.edit_origin, WorkOrigin::Original);
    }
}
