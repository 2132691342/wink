//! 书架：作品与集合。
//!
//! 左侧是集合（全部作品、未归类、各个集合），右侧是概览统计、筛选工具条与作品卡片。

use cpui::{IconName, Style, Ui};

use wink_core::model::{Work, WorkOrigin, WorkStatus};
use wink_core::{Id, split_list};

use crate::button::{ButtonLook, ButtonSize, ButtonSpec, button};
use crate::settings;
use crate::theme::{accent_tint, card_shadow};
use crate::ui_kit;
use crate::{Wink, WorkEntry};

/// 书架的状态。
pub struct Library {
    /// 全部作品，最近修改的在前。
    pub works: Vec<WorkEntry>,
    /// 全部集合。
    pub collections: Vec<wink_core::model::Collection>,
    /// 当前选中的集合；`None` 为「全部作品」。
    pub filter_collection: Option<Id>,
    /// 状态筛选；`None` 为全部状态。
    pub filter_status: Option<WorkStatus>,
    /// 搜索词。
    pub query_text: String,
    /// 正在编辑的作品；`None` 表示新建。
    pub editing: Option<Id>,
    /// 编辑对话框里的书名。
    pub edit_title: String,
    /// 编辑对话框里的作者。
    pub edit_author: String,
    /// 编辑对话框里的简介。
    pub edit_synopsis: String,
    /// 编辑对话框里的分类。
    pub edit_category: String,
    /// 编辑对话框里的标签（逗号分隔）。
    pub edit_tags: String,
    /// 编辑对话框里的状态。
    pub edit_status: WorkStatus,
    /// 编辑对话框里的来源。
    pub edit_origin: WorkOrigin,
    /// 新建集合的名字。
    pub new_collection: String,
}

impl Library {
    /// 读出全部作品与集合。
    /// # Errors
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
            filter_collection: None,
            filter_status: None,
            query_text: String::new(),
            editing: None,
            edit_title: String::new(),
            edit_author: String::new(),
            edit_synopsis: String::new(),
            edit_category: String::new(),
            edit_tags: String::new(),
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
            .filter_collection
            .is_some_and(|id| id != 0 && !self.collections.iter().any(|collection| collection.id == id))
        {
            self.filter_collection = None;
        }
    }

    /// 清除搜索词与状态筛选，回到「全部作品」。
    pub fn clear_filter(&mut self) {
        self.filter_collection = None;
        self.filter_status = None;
        self.query_text.clear();
    }

    /// 符合当前筛选条件的作品。
    pub fn visible(&self) -> Vec<&WorkEntry> {
        let query_text = self.query_text.trim().to_lowercase();
        self.works
            .iter()
            .filter(|entry| match self.filter_collection {
                // 集合标识 0 是「未归类」的哨兵：没有加入任何集合的作品。
                Some(0) => entry.collections.is_empty(),
                Some(collection) => entry.collections.contains(&collection),
                None => true,
            })
            .filter(|entry| self.filter_status.is_none_or(|status| entry.work.work_status == status))
            .filter(|entry| {
                query_text.is_empty()
                    || entry.work.work_title.to_lowercase().contains(&query_text)
                    || entry.work.author_name.to_lowercase().contains(&query_text)
                    || entry
                        .work
                        .work_tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&query_text))
            })
            .collect()
    }

    /// 把作品 `work` 的信息读进编辑对话框。
    pub fn begin_edit(&mut self, work: Option<&Work>) {
        match work {
            Some(work) => {
                self.editing = Some(work.id);
                self.edit_title = work.work_title.clone();
                self.edit_author = work.author_name.clone();
                self.edit_synopsis = work.work_synopsis.clone();
                self.edit_category = work.work_category.clone();
                self.edit_tags = work.work_tags.join(", ");
                self.edit_status = work.work_status;
                self.edit_origin = work.work_origin;
            }
            None => {
                self.editing = Some(0);
                self.edit_title.clear();
                self.edit_author.clear();
                self.edit_synopsis.clear();
                self.edit_category.clear();
                self.edit_tags.clear();
                self.edit_status = WorkStatus::Drafting;
                self.edit_origin = WorkOrigin::Original;
            }
        }
    }

    /// 保存编辑对话框里的作品信息，返回保存后的作品。
    /// # Errors
    /// 写入全局库失败。
    pub fn save_edit(&mut self, store: &wink_store::Store) -> Result<Work, wink_store::Error> {
        let title = self.edit_title.trim().to_owned();
        let author = self.edit_author.trim().to_owned();
        let mut work = match self.editing {
            Some(id) if id > 0 => store
                .work(id)?
                .ok_or_else(|| wink_store::Error::Data(format!("作品 {id} 不存在")))?,
            _ => store.create_work(&title, &author)?,
        };
        work.work_title = title;
        work.author_name = author;
        work.work_synopsis = self.edit_synopsis.trim().to_owned();
        work.work_category = self.edit_category.trim().to_owned();
        work.work_tags = split_list(&self.edit_tags);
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
        ui.row().fill().items_stretch().bg(theme.background).children(|ui| {
            Self::sidebar(app, ui);
            Self::content(app, ui);
        });
        Self::import_dialog(app, ui);
        Self::work_dialog(app, ui);
    }

    /// 左侧集合栏。
    fn sidebar(app: &mut Wink, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let total = app.library.works.len();
        let unclassified = app
            .library
            .works
            .iter()
            .filter(|entry| entry.collections.is_empty())
            .count();
        ui.column()
            .w(248)
            .p(16)
            .gap(6)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                ui.row().w_fill().gap(10).items_center().py(4).children(|ui| {
                    ui_kit::logo(ui, 32.0);
                    ui.column().gap(0).children(|ui| {
                        ui.text("wink").font_bold().text_size(17);
                        ui.text("AI 小说工作台").muted().text_sm();
                    });
                });
                ui.separator();
                ui.sidebar_label("书架");
                if ui_kit::nav_row(
                    ui,
                    "collection-all",
                    IconName::Files,
                    "全部作品",
                    app.library.filter_collection.is_none(),
                    Some(total.to_string()),
                ) {
                    app.library.filter_collection = None;
                }
                if ui_kit::nav_row(
                    ui,
                    "collection-none",
                    IconName::Folder,
                    "未归类",
                    app.library.filter_collection == Some(0),
                    Some(unclassified.to_string()),
                ) {
                    app.library.filter_collection = Some(0);
                }
                for collection in app.library.collections.clone() {
                    let id = collection.id;
                    let count = app
                        .library
                        .works
                        .iter()
                        .filter(|entry| entry.collections.contains(&id))
                        .count();
                    if ui_kit::nav_row(
                        ui,
                        ("collection", id),
                        IconName::FolderOpen,
                        &collection.collection_name,
                        app.library.filter_collection == Some(id),
                        Some(count.to_string()),
                    ) {
                        app.library.filter_collection = Some(id);
                    }
                }
                ui.separator();
                ui.sidebar_label("新建集合");
                ui.row().w_fill().gap(6).children(|ui| {
                    ui.text_input(&mut app.library.new_collection)
                        .placeholder("集合名")
                        .w_fill();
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
                    .find(|c| Some(c.id) == app.library.filter_collection)
                    .cloned()
                    && button(
                        ui,
                        "collection-delete",
                        ButtonSpec::new("删除这个集合")
                            .icon(IconName::Trash)
                            .look(ButtonLook::Ghost)
                            .fill_width(),
                    )
                {
                    app.confirm_delete = Some(crate::DeleteRequest::for_action(
                        crate::DeleteAction::Collection(collection.id),
                        None,
                    ));
                }
                ui.spacer();
                ui.container(
                    Style::column()
                        .w_fill()
                        .p(12)
                        .gap(4)
                        .bg(accent_tint(&theme))
                        .rounded(12),
                )
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.icon(IconName::Shield).size(14).text_color(theme.accent);
                        ui.text("本地优先").font_bold().text_sm().text_color(theme.accent);
                    });
                    ui.text("作品与密钥都只存在这台电脑上。").text_sm().muted();
                });
            });
    }

    /// 右侧内容：页头、提示、统计、筛选与作品网格。
    fn content(app: &mut Wink, ui: &mut Ui<'_>) {
        let visible_count = app.library.visible().len();
        ui.column().fill().px(24).py(20).gap(14).children(|ui| {
            ui_kit::page_header(
                ui,
                "我的书架",
                "新建一部作品，或导入一本 TXT 让 wink 按卷章切开。",
                |ui| {
                    if button(
                        ui,
                        "work-import",
                        ButtonSpec::new("导入 TXT")
                            .look(ButtonLook::Outline)
                            .icon(IconName::Upload)
                            .size(ButtonSize::Medium)
                            .loading(app.importing)
                            .disabled(app.importing),
                    ) {
                        ui.show_file_dialog(
                            "import",
                            cpui::FileDialog::open_files()
                                .title("导入 TXT 小说")
                                .filter("文本", &["txt", "md"]),
                        );
                    }
                    if button(
                        ui,
                        "work-create",
                        ButtonSpec::new("新建作品")
                            .icon(IconName::Plus)
                            .size(ButtonSize::Medium),
                    ) {
                        app.library.begin_edit(None);
                        ui.open_dialog("work");
                    }
                },
            );

            if crate::onboarding::needs_model(app) {
                Self::model_banner(app, ui);
            }

            Self::stats(app, ui);

            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text_input(&mut app.library.query_text)
                    .placeholder("搜索书名、作者、标签")
                    .icon(IconName::Search)
                    .w(280);
                let statuses = [(None, "全部状态".to_owned())]
                    .into_iter()
                    .chain(
                        WorkStatus::ALL
                            .into_iter()
                            .map(|status| (Some(status), status.label().to_owned())),
                    )
                    .collect::<Vec<_>>();
                ui.select(&mut app.library.filter_status, &statuses).w(130);
                ui.spacer();
                ui.text(format!("显示 {visible_count} 部"))
                    .muted()
                    .text_sm()
                    .tabular_nums(true);
            });

            let visible: Vec<WorkEntry> = app.library.visible().into_iter().cloned().collect();
            if visible.is_empty() {
                Self::empty_library(app, ui);
            } else {
                Self::grid(app, ui, &visible);
            }
        });
    }

    /// 还没配置模型时的提示横幅。
    fn model_banner(app: &mut Wink, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        ui.container(
            Style::row()
                .w_fill()
                .gap(12)
                .p(12)
                .items_center()
                .bg(accent_tint(&theme))
                .border(1, theme.accent.alpha(0.25))
                .rounded(12),
        )
        .children(|ui| {
            ui_kit::icon_tile(ui, IconName::Sparkle, 36.0, true);
            ui.column().gap(2).layout_priority(1.0).children(|ui| {
                ui.text("还没配置模型，AI 功能暂时用不了").font_bold().text_sm();
                ui.text("编辑器、书架、导出与版本历史照常使用。").muted().text_sm();
            });
            if button(
                ui,
                "library-setup-model",
                ButtonSpec::new("去配置")
                    .look(ButtonLook::Outline)
                    .icon(IconName::Settings),
            ) {
                app.show_settings = true;
                app.settings.settings_section = settings::Section::Providers;
                app.settings.reload(&app.store);
            }
        });
    }

    /// 书架顶部四个统计块。
    fn stats(app: &mut Wink, ui: &mut Ui<'_>) {
        let works = &app.library.works;
        let total_words: i64 = works.iter().map(|entry| entry.work.word_count).sum();
        let drafting = works
            .iter()
            .filter(|entry| matches!(entry.work.work_status, WorkStatus::Drafting | WorkStatus::Active))
            .count();
        let completed = works
            .iter()
            .filter(|entry| entry.work.work_status == WorkStatus::Completed)
            .count();
        ui.grid(190).gap(12).children(|ui| {
            ui_kit::stat_tile(ui, IconName::Bookmark, &works.len().to_string(), "部作品");
            ui_kit::stat_tile(
                ui,
                IconName::PenTool,
                &crate::text::format_words(total_words.max(0) as usize),
                "总字数",
            );
            ui_kit::stat_tile(ui, IconName::Flame, &drafting.to_string(), "创作中");
            ui_kit::stat_tile(ui, IconName::Check, &completed.to_string(), "已完本");
        });
    }

    /// 空书架或筛选无结果。
    fn empty_library(app: &mut Wink, ui: &mut Ui<'_>) {
        let filtered = !app.library.works.is_empty();
        if filtered {
            ui_kit::empty_state(
                ui,
                IconName::Search,
                "没有符合条件的作品",
                "换个搜索词，或者把状态筛选改回「全部」。",
                |ui| {
                    if button(
                        ui,
                        "library-clear-filter",
                        ButtonSpec::new("清除筛选")
                            .look(ButtonLook::Outline)
                            .size(ButtonSize::Medium),
                    ) {
                        app.library.clear_filter();
                    }
                },
            );
        } else {
            ui_kit::empty_state(
                ui,
                IconName::Bookmark,
                "还没有作品",
                "点「新建作品」开始，或者导入一本 TXT 小说。",
                |ui| {
                    if button(
                        ui,
                        "library-empty-create",
                        ButtonSpec::new("新建第一部作品")
                            .icon(IconName::Plus)
                            .size(ButtonSize::Medium),
                    ) {
                        app.library.begin_edit(None);
                        ui.open_dialog("work");
                    }
                },
            );
        }
    }

    /// 作品卡片网格。
    fn grid(app: &mut Wink, ui: &mut Ui<'_>, visible: &[WorkEntry]) {
        let theme = ui.theme();
        let mut open = None;
        let mut edit = None;
        let mut delete = None;
        ui.scroll().fill().children(|ui| {
            ui.grid(340).gap(14).children(|ui| {
                for entry in visible {
                    let work = &entry.work;
                    ui.key(work.id, |ui| {
                        let border = if work.work_status == WorkStatus::Active {
                            theme.accent
                        } else {
                            theme.border
                        };
                        let card = ui
                            .column()
                            .w_fill()
                            .p(14)
                            .gap(10)
                            .bg(theme.surface)
                            .border(1, border)
                            .rounded(14)
                            .shadow(10, 2, card_shadow(&theme));
                        let card = card
                            .hover(move |s| s.border(1, theme.accent).shadow(16, 4, card_shadow(&theme)))
                            .active(move |s| s.bg(theme.background));
                        let (_, response) = card.children_with_response(|ui| {
                            ui.row().w_fill().gap(12).items_start().children(|ui| {
                                ui_kit::book_cover(ui, &work.work_title, 68.0, 94.0);
                                ui.column().w_fill().gap(4).layout_priority(1.0).children(|ui| {
                                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                                        ui.text(&work.work_title)
                                            .font_bold()
                                            .text_size(15)
                                            .truncate()
                                            .layout_priority(1.0);
                                        ui.badge(work.work_status.label()).tone(status_tone(work.work_status));
                                    });
                                    let meta = if work.author_name.is_empty() {
                                        "未署名".to_owned()
                                    } else {
                                        work.author_name.clone()
                                    };
                                    ui.row().gap(6).items_center().children(|ui| {
                                        ui.text(meta).muted().text_sm().truncate();
                                        if !work.work_category.is_empty() {
                                            ui.text(format!("· {}", work.work_category))
                                                .muted()
                                                .text_sm()
                                                .truncate();
                                        }
                                    });
                                    if work.work_synopsis.is_empty() {
                                        ui.text("还没有简介").muted().text_sm().line_clamp(2);
                                    } else {
                                        ui.text(&work.work_synopsis).text_sm().line_clamp(2);
                                    }
                                    ui.row().gap(10).items_center().children(|ui| {
                                        ui.icon(IconName::PenTool).size(12).text_color(theme.muted_foreground);
                                        ui.text(format!("{} 字", work.word_count))
                                            .muted()
                                            .text_sm()
                                            .tabular_nums(true);
                                        ui.text(entry_label(work.work_origin)).muted().text_sm();
                                    });
                                });
                            });
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                if !work.work_tags.is_empty() {
                                    ui.flow().gap(4).layout_priority(1.0).children(|ui| {
                                        for tag in work.work_tags.iter().take(3) {
                                            ui.badge(tag);
                                        }
                                    });
                                }
                                ui.spacer();
                                if button(ui, "work-edit", ButtonSpec::new("编辑").look(ButtonLook::Ghost)) {
                                    edit = Some(work.id);
                                }
                                if button(
                                    ui,
                                    "work-delete",
                                    ButtonSpec::new("删除").icon(IconName::Trash).look(ButtonLook::Ghost),
                                ) {
                                    delete = Some(work.id);
                                }
                            });
                        });
                        if response.hovered() {
                            ui.set_cursor(cpui::CursorIcon::Pointer);
                        }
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
            // 删作品会连库文件一起删掉，先问一声。
            app.confirm_delete = Some(crate::DeleteRequest::for_action(crate::DeleteAction::Work(id), None));
        }
        if let Some(id) = open
            && let Err(error) = app.open_work(id)
        {
            app.notify(format!("打开失败：{error}"), true);
        }
    }

    /// 作品信息对话框：新建与编辑共用。
    fn work_dialog(app: &mut Wink, ui: &mut Ui<'_>) {
        let editing = app.library.editing;
        let is_new = editing.is_some_and(|id| id == 0);
        ui.dialog("work")
            .title(if is_new { "新建作品" } else { "编辑作品" })
            .children(|ui| {
                ui.text(if is_new {
                    "先起个书名，其余信息以后随时可以改。"
                } else {
                    "改完点保存，书架会立刻更新。"
                })
                .muted()
                .text_sm();
                ui.form().children(|ui| {
                    ui.field("书名")
                        .required()
                        .children(|ui| ui.text_input(&mut app.library.edit_title).w_fill().response());
                    ui.field("作者")
                        .children(|ui| ui.text_input(&mut app.library.edit_author).w_fill().response());
                    ui.field("分类").children(|ui| {
                        ui.text_input(&mut app.library.edit_category)
                            .placeholder("玄幻 / 悬疑 / 都市……")
                            .w_fill()
                            .response()
                    });
                    ui.field("标签").children(|ui| {
                        ui.text_input(&mut app.library.edit_tags)
                            .placeholder("逗号分隔，如：群像, 热血")
                            .w_fill()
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
                        .children(|ui| ui.textarea(&mut app.library.edit_synopsis).max_rows(5).response());
                });
                ui.separator();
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
                        .icon(IconName::Check)
                        .size(ButtonSize::Medium)
                        .disabled(app.library.edit_title.trim().is_empty());
                    if button(ui, "work-save", spec) {
                        match app.library.save_edit(&app.store) {
                            Ok(work) => {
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
    ///
    /// 大文件逐章建库要几秒，所以丢给后台线程；导入完成后由 `Wink::apply` 打开新作品。
    fn import_dialog(app: &mut Wink, ui: &mut Ui<'_>) {
        if let Some(paths) = ui.file_dialog_result("import").map(<[std::path::PathBuf]>::to_vec) {
            for path in paths {
                app.importing = true;
                app.start(crate::runner::Job::ImportTxt { path });
            }
        }
    }
}

/// 状态徽标配色。
fn status_tone(status: WorkStatus) -> cpui::Tone {
    match status {
        WorkStatus::Active => cpui::Tone::Success,
        WorkStatus::Completed => cpui::Tone::Accent,
        WorkStatus::Abandoned => cpui::Tone::Warning,
        WorkStatus::Archived => cpui::Tone::Neutral,
        WorkStatus::Drafting => cpui::Tone::Neutral,
    }
}

/// 来源短标签。
fn entry_label(origin: WorkOrigin) -> &'static str {
    match origin {
        WorkOrigin::Original => "原创",
        WorkOrigin::Adaptation => "改编",
        WorkOrigin::Sequel => "续作",
        WorkOrigin::Fanwork => "同人",
        WorkOrigin::Derivative => "二创",
        WorkOrigin::Reference => "资料",
    }
}

/// 一次 TXT 导入的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportSummary {
    /// 新建的作品。
    pub work: Id,
    /// 书名（取自文件名）。
    pub work_title: String,
    /// 卷数。
    pub volumes: usize,
    /// 章数。
    pub chapters: usize,
    /// 正文字数。
    pub words: usize,
}

/// 把 TXT 按「第 N 卷 / 第 N 章」导入为新作品，第一个标题之前归入「序章」。
/// # Errors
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
        work_title: title,
        volumes,
        chapters,
        words,
    })
}

/// 这一行是否是章节或卷的标题：`第…章`、`第…卷` 等。
fn is_heading(line: &str, suffixes: &[&str]) -> bool {
    line.starts_with('第') && suffixes.iter().any(|suffix| line.contains(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 书架筛选、编辑表单与 TXT 导入的长链路。
    #[test]
    fn library_filter_edit_and_txt_import_flow() {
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
        library.filter_collection = Some(7);
        assert_eq!(library.visible().len(), 1);
        library.filter_collection = Some(0);
        assert_eq!(library.visible().len(), 1, "集合 0 表示未归类");
        assert_eq!(library.visible()[0].work.work_title, "雨夜");
        library.filter_collection = None;
        library.filter_status = Some(WorkStatus::Completed);
        assert_eq!(library.visible().len(), 1);
        library.filter_status = None;
        library.query_text = "回响".to_owned();
        assert_eq!(library.visible().len(), 1);
        library.query_text = "玄幻".to_owned();
        assert_eq!(library.visible().len(), 2);
        library.query_text = "不存在".to_owned();
        assert!(library.visible().is_empty());

        // 编辑对话框：从作品带出表单，新建时清空。
        let work = library.works[0].work.clone();
        library.begin_edit(Some(&work));
        assert_eq!(library.editing, Some(work.id));
        assert_eq!(library.edit_title, work.work_title);
        assert_eq!(library.edit_tags, work.work_tags.join(", "));
        assert_eq!(library.edit_status, work.work_status);
        library.begin_edit(None);
        assert_eq!(library.editing, Some(0));
        assert!(library.edit_title.is_empty());
        assert_eq!(library.edit_origin, WorkOrigin::Original);
        // 标题行识别与 TXT 导入。
        assert!(is_heading("第一章 下山", &["章"]));
        assert!(is_heading("第十二回 夜雨", &["回"]));
        assert!(is_heading("第一卷 少年游", &["卷", "部", "篇"]));
        assert!(!is_heading("他走进了第一章里描述的地方", &["章"]));
        assert!(!is_heading("序章", &["章"]));
        assert!(!is_heading("第 3 年", &["章"]));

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
        assert_eq!(summary.work_title, "剑与回响");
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

        // 很长的行里提到「章」不算标题。
        let long_file = root.join("长句.txt");
        let long = format!("他说他读过{}", "很长的一章".repeat(20));
        std::fs::write(&long_file, format!("{long}\n")).unwrap();
        let summary = import_txt(&store, &long_file).unwrap();
        assert_eq!(summary.volumes, 0);
        assert_eq!(summary.chapters, 1);

        drop(db);
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }
}
