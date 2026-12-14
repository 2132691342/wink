//! 工作区的状态：导航分区、全部数据，以及后台任务结果如何落地。

use std::collections::BTreeSet;

use cpui::IconName;

use wink_agent::actions::{ActionInput, ActionKind, Strength};
use wink_core::ai::{Message, MessageKind, SessionMode, Skill};
use wink_core::model::{
    Beat, Chapter, ChapterKind, Character, Document, Entity, EntityKind, Foreshadowing, Outline, Work,
};
use wink_core::text::{HeadingAlign, NumberStyle};
use wink_core::{Id, now_ms};
use wink_store::WorkDb;
use wink_store::work::{ExportFormat, ExportOptions};

use crate::runner::{Job, JobResult, JobTag};

/// 自动保存的等待时长：正文停手这么久之后写一次库，边打字边写太费。
pub const AUTOSAVE_IDLE_MS: i64 = 2000;

/// 把会话消息里的角色换成存库用的文字。
pub fn role_name(role: wink_core::chat::ChatRole) -> &'static str {
    match role {
        wink_core::chat::ChatRole::System => "system",
        wink_core::chat::ChatRole::User => "user",
        wink_core::chat::ChatRole::Assistant => "assistant",
        wink_core::chat::ChatRole::Tool => "tool",
    }
}

/// 左侧导航的分区。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    /// 章节。
    Chapters,
    /// 人物。
    Characters,
    /// 设定：物品、势力、地点、技能、生物。
    World,
    /// 伏笔。
    Foreshadowing,
    /// 大纲与节拍。
    Outline,
    /// 设定与素材文档。
    Documents,
    /// 技能。
    Skills,
    /// 创作待办。
    Todo,
}

impl Nav {
    /// 全部分区，顺序即导航顺序。
    pub const ALL: [Nav; 8] = [
        Nav::Chapters,
        Nav::Characters,
        Nav::World,
        Nav::Foreshadowing,
        Nav::Outline,
        Nav::Documents,
        Nav::Skills,
        Nav::Todo,
    ];

    /// 名称。
    pub fn label(self) -> &'static str {
        match self {
            Nav::Chapters => "章节",
            Nav::Characters => "人物",
            Nav::World => "设定",
            Nav::Foreshadowing => "伏笔",
            Nav::Outline => "大纲",
            Nav::Documents => "文档",
            Nav::Skills => "技能",
            Nav::Todo => "待办",
        }
    }

    /// 图标。
    pub(super) fn icon(self) -> IconName {
        match self {
            Nav::Chapters => IconName::Bookmark,
            Nav::Characters => IconName::Users,
            Nav::World => IconName::Globe,
            Nav::Foreshadowing => IconName::Pin,
            Nav::Outline => IconName::ListTree,
            Nav::Documents => IconName::FileText,
            Nav::Skills => IconName::Sparkle,
            Nav::Todo => IconName::SquareCheck,
        }
    }
}

/// 快捷动作的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionResult {
    /// 做了哪个动作。
    pub action_kind: ActionKind,
    /// 原文。
    pub original_text: String,
    /// 结果文字。
    pub result_text: String,
    /// 消痕前后的痕迹数（仅消痕）。
    pub trace_counts: Option<(usize, usize)>,
}

/// 工作区的状态。
pub struct Workspace {
    /// 作品。
    pub work: Work,
    /// 作品库。
    pub db: WorkDb,
    /// 当前导航分区。
    pub nav: Nav,
    /// 全部章节。
    pub chapters: Vec<Chapter>,
    /// 当前打开的章节。
    pub current: Option<Chapter>,
    /// 打开章节时读到的正文，用来判断是否有未保存的修改。
    pub saved_content: String,
    /// 编辑器里正在输入的正文（受控值）。
    pub draft: String,
    /// 最近一次保存成功的时间，Unix 毫秒。
    pub last_saved: i64,
    /// 正文改了但还没到自动保存的时机：`Some(最后改动时间)`。
    ///
    /// 停手一小会儿才存，边打字边写库太费；见 [`Workspace::poll_autosave`]。
    pub autosave_pending: Option<i64>,
    /// 全部人物。
    pub characters: Vec<Character>,
    /// 正在查看的人物。
    pub character: Option<Id>,
    /// 全部实体。
    pub entities: Vec<Entity>,
    /// 正在查看的实体。
    pub entity: Option<Id>,
    /// 设定页的种类筛选。
    pub entity_kind: EntityKind,
    /// 全部伏笔。
    pub foreshadowings: Vec<Foreshadowing>,
    /// 正在查看的伏笔。
    pub foreshadowing: Option<Id>,
    /// 全书大纲。
    pub outline: Outline,
    /// 全部节拍。
    pub beats: Vec<Beat>,
    /// 全部文档。
    pub documents: Vec<Document>,
    /// 正在查看的文档。
    pub document: Option<Id>,
    /// 全部技能。
    pub skills: Vec<Skill>,
    /// 正在查看的技能。
    pub skill: Option<Id>,
    /// 章节树的展开状态。
    pub expanded: BTreeSet<Id>,
    /// 新建章节的标题。
    pub new_chapter: String,
    /// 章节属性面板的显示。
    pub show_meta: bool,
    /// 当前会话。
    pub session: Option<Id>,
    /// 当前会话的消息。
    pub messages: Vec<Message>,
    /// 正在生成的回复（流式）。
    pub streaming: String,
    /// 正在生成的思考内容（流式）。
    pub reasoning: String,
    /// 本轮的工具步骤：（工具名、摘要、是否成功）。
    pub steps: Vec<(String, String, Option<bool>)>,
    /// 输入框里的文字。
    pub input: String,
    /// 当前使用的模型。
    pub model: Option<Id>,
    /// 快捷动作的附加要求。
    pub action_note: String,
    /// 消痕的强度。
    pub strength: Strength,
    /// 快捷动作的结果。
    pub action_result: Option<ActionResult>,
    /// 导航栏宽度。
    pub nav_width: f32,
    /// AI 面板宽度。
    pub ai_width: f32,
    /// 是否显示 AI 面板。
    pub show_ai: bool,
    /// 工具栏上的「保存」被按下：界面层（持有全局库）负责真正写入。
    pub want_save: bool,
    /// 导出的格式。
    pub export_format: ExportFormat,
    /// 导出的章节编号写法。
    pub export_number_style: NumberStyle,
    /// 导出的标题对齐方式。
    pub export_heading_align: HeadingAlign,
    /// 导出是否包含正文。
    pub export_include_body: bool,
    /// 导出是否包含章纲。
    pub export_include_outline: bool,
    /// 导出是否包含设定文档。
    pub export_include_documents: bool,
    /// 导出是否包含全书大纲。
    pub export_include_story_outline: bool,
    /// 最近一次导出的结果说明；`error` 为真时说明是失败。
    pub export_note: Option<(String, bool)>,
    /// 正在预览的版本。
    pub history_preview: Option<Id>,
    /// 最近一次版本操作的结果说明；`error` 为真时说明是失败。
    pub history_note: Option<(String, bool)>,
    /// 新建待办时输入的标题。
    pub new_task: String,
    /// 等用户确认的删除：由工作区转交给应用层弹确认框，确认后才真删。
    pub pending_delete: Option<crate::DeleteAction>,
    /// 删除确认框里的补充说明，如「这一卷里还有 3 章」。
    pub delete_note: Option<String>,
    /// 自动保存失败的原因，显示一次后清空。
    pub save_error: Option<String>,
}

impl Workspace {
    /// 打开作品 `work` 的工作区。
    ///
    /// # Errors
    ///
    /// 读取作品库失败。
    pub fn new(work: Work, db: WorkDb, store: &wink_store::Store) -> Result<Workspace, wink_store::Error> {
        let mut workspace = Workspace {
            work,
            db,
            nav: Nav::Chapters,
            chapters: Vec::new(),
            current: None,
            saved_content: String::new(),
            draft: String::new(),
            last_saved: 0,
            autosave_pending: None,
            characters: Vec::new(),
            character: None,
            entities: Vec::new(),
            entity: None,
            entity_kind: EntityKind::Item,
            foreshadowings: Vec::new(),
            foreshadowing: None,
            outline: Outline::default(),
            beats: Vec::new(),
            documents: Vec::new(),
            document: None,
            skills: Vec::new(),
            skill: None,
            expanded: BTreeSet::new(),
            new_chapter: String::new(),
            show_meta: true,
            session: None,
            messages: Vec::new(),
            streaming: String::new(),
            reasoning: String::new(),
            steps: Vec::new(),
            input: String::new(),
            model: None,
            action_note: String::new(),
            strength: Strength::Medium,
            action_result: None,
            nav_width: 260.0,
            ai_width: 380.0,
            show_ai: true,
            want_save: false,
            export_format: ExportFormat::Text,
            export_number_style: NumberStyle::Chinese,
            export_heading_align: HeadingAlign::Center,
            export_include_body: true,
            export_include_outline: false,
            export_include_documents: false,
            export_include_story_outline: false,
            export_note: None,
            history_preview: None,
            history_note: None,
            new_task: String::new(),
            pending_delete: None,
            delete_note: None,
            save_error: None,
        };
        workspace.model = store.resolve_slot(wink_core::ai::Slot::Chat)?.map(|model| model.id);
        workspace.reload();
        if let Some(first) = workspace
            .chapters
            .iter()
            .find(|chapter| chapter.chapter_kind != ChapterKind::Volume)
            .cloned()
        {
            workspace.open_chapter(first.id);
        }
        Ok(workspace)
    }

    /// 重新读出作品库里的全部内容。
    pub fn reload(&mut self) {
        self.chapters = self.db.chapters().unwrap_or_default();
        self.characters = self.db.characters().unwrap_or_default();
        self.entities = self.db.entities().unwrap_or_default();
        self.foreshadowings = self.db.foreshadowings().unwrap_or_default();
        self.outline = self.db.outline().unwrap_or_default();
        self.beats = self.db.beats().unwrap_or_default();
        self.documents = self.db.documents().unwrap_or_default();
        self.skills = self.db.skills().unwrap_or_default();
        self.work.word_count = self.db.total_word_count().unwrap_or(0);
        for chapter in self
            .chapters
            .iter()
            .filter(|chapter| chapter.chapter_kind == ChapterKind::Volume)
        {
            self.expanded.insert(chapter.id);
        }
        if let Some(current) = &self.current
            && let Some(fresh) = self.chapters.iter().find(|chapter| chapter.id == current.id)
        {
            self.current = Some(fresh.clone());
        }
        if let Some(session) = self.session {
            self.messages = self.db.messages(session).unwrap_or_default();
        }
    }

    /// 打开一章。切换前先把未保存的正文落盘，避免草稿被覆盖。
    pub fn open_chapter(&mut self, id: Id) {
        self.save_before_switch();
        let Some(chapter) = self.chapters.iter().find(|chapter| chapter.id == id).cloned() else {
            return;
        };
        self.saved_content = chapter.chapter_content.clone();
        self.draft = chapter.chapter_content.clone();
        self.current = Some(chapter);
        self.nav = Nav::Chapters;
        self.action_result = None;
    }

    /// 离开当前章节前把改动写回去。
    ///
    /// 只在真的脏了时才写；失败留一条提示，因为此时草稿马上就要被别的章节覆盖，
    /// 不提醒的话用户会以为存进去了。
    pub fn save_before_switch(&mut self) {
        if !self.dirty() {
            return;
        }
        let Some(chapter) = &mut self.current else { return };
        if !chapter.chapter_content.is_empty() {
            let _ = self.db.add_revision(
                chapter.id,
                &chapter.chapter_title,
                &chapter.chapter_content,
                wink_core::model::ChangeSource::Manual,
            );
        }
        chapter.chapter_content = self.draft.clone();
        chapter.updated_by = wink_core::Actor::User.label().to_owned();
        match self.db.update_chapter(chapter) {
            Ok(()) => {
                self.saved_content = self.draft.clone();
                self.last_saved = now_ms();
                self.chapters = self.db.chapters().unwrap_or_default();
            }
            Err(error) => {
                self.save_error = Some(format!("自动保存失败：{error}"));
            }
        }
    }

    /// 当前章节是否有未保存的修改。
    pub fn dirty(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|chapter| chapter.chapter_content != self.draft)
    }

    /// 把编辑器里的正文写回当前章节（内容没变时不写）。返回是否写了。
    pub fn save_chapter(&mut self, store: &wink_store::Store) -> bool {
        let saved = self.save_chapter_inner().unwrap_or(false);
        if saved {
            let _ = store.refresh_word_count(self.work.id);
        }
        saved
    }

    /// 保存正文的主体：留快照、写章节、刷新字数。
    ///
    /// 返回是否有改动被写下；写库失败时把错误抛出去，由调用方决定怎么说。
    fn save_chapter_inner(&mut self) -> Result<bool, wink_store::Error> {
        let Some(chapter) = &mut self.current else {
            return Ok(false);
        };
        if chapter.chapter_content == self.draft {
            return Ok(false);
        }
        if !chapter.chapter_content.is_empty() {
            let _ = self.db.add_revision(
                chapter.id,
                &chapter.chapter_title,
                &chapter.chapter_content,
                wink_core::model::ChangeSource::Manual,
            );
        }
        chapter.chapter_content = self.draft.clone();
        chapter.updated_by = wink_core::Actor::User.label().to_owned();
        self.db.update_chapter(chapter)?;
        let id = chapter.id;
        self.work.word_count = self.db.total_word_count().unwrap_or(0);
        self.saved_content = self.draft.clone();
        self.last_saved = now_ms();
        if let Some(fresh) = self.db.chapter(id).ok().flatten() {
            self.current = Some(fresh);
        }
        self.chapters = self.db.chapters().unwrap_or_default();
        Ok(true)
    }

    /// 切换会话。
    pub fn open_session(&mut self, id: Option<Id>) {
        self.session = id;
        self.streaming.clear();
        self.reasoning.clear();
        self.steps.clear();
        self.messages = id
            .map(|id| self.db.messages(id).unwrap_or_default())
            .unwrap_or_default();
    }

    /// 这个作品的会话列表，最近活跃的在前。
    ///
    /// 读库失败时给空列表：会话只是历史，坏了不该让整个面板打不开。
    pub fn sessions(&self) -> Vec<wink_core::ai::Session> {
        self.db.sessions().unwrap_or_default()
    }

    /// 发起一轮对话：先存用户的消息，再交给后台线程。
    pub fn send(&mut self, prompt: String) -> Option<Job> {
        let prompt = prompt.trim().to_owned();
        if prompt.is_empty() {
            return None;
        }
        let model = self.model?;
        let session = match self.session {
            Some(id) => id,
            None => {
                let title: String = prompt.chars().take(24).collect();
                let created = self
                    .db
                    .create_session(&title, SessionMode::Chat, None, Some(model))
                    .ok()?;
                self.session = Some(created.id);
                created.id
            }
        };
        let _ = self.db.add_message(&Message {
            id: 0,
            session_id: session,
            message_role: "user".to_owned(),
            message_kind: MessageKind::Text,
            speaker_name: None,
            message_content: prompt,
            reasoning_content: None,
            message_tool_calls: "[]".to_owned(),
            tool_call_id: None,
            token_usage: None,
            model_id: None,
            created_at: 0,
        });
        self.messages = self.db.messages(session).unwrap_or_default();
        self.streaming.clear();
        self.reasoning.clear();
        self.steps.clear();
        Some(Job::Chat {
            work: self.work.id,
            session,
            agent: None,
            model,
            allowlist: Vec::new(),
        })
    }

    /// 对当前章节的选中文字发起快捷动作。
    pub fn act(&mut self, kind: ActionKind, selection: Option<String>) -> Option<Job> {
        let chapter = self.current.as_ref()?;
        let model = self.model?;
        let selection = selection
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_else(|| self.draft.clone());
        let input = ActionInput {
            selected_text: selection.clone(),
            context_before: String::new(),
            context_after: String::new(),
            action_instruction: self.action_note.trim().to_owned(),
            work_rules: String::new(),
        };
        Some(Job::Action {
            work: self.work.id,
            chapter: chapter.id,
            kind,
            input: Box::new(input),
            model,
            strength: self.strength,
        })
    }

    /// 应用后台任务的结果。
    pub fn on_job_result(&mut self, result: JobResult) {
        match result {
            // 导入与导出由应用层处理：它们不属于某个工作区。
            JobResult::Imported { .. } | JobResult::SkillImported { .. } | JobResult::Exported { .. } => {}
            JobResult::Delta { text, reasoning, .. } => {
                self.streaming.push_str(&text);
                self.reasoning.push_str(&reasoning);
            }
            JobResult::ToolStep { tool, summary, ok, .. } => {
                if ok.is_none() {
                    self.steps.push((tool, summary, None));
                } else if let Some(step) = self
                    .steps
                    .iter_mut()
                    .rev()
                    .find(|step| step.0 == tool && step.2.is_none())
                {
                    step.2 = ok;
                }
            }
            JobResult::Chat {
                session,
                messages,
                usage,
                ..
            } => {
                self.streaming.clear();
                self.reasoning.clear();
                for message in messages {
                    let kind = if message.message_role == wink_core::chat::ChatRole::Tool {
                        MessageKind::ToolResult
                    } else if message.tool_calls.is_empty() {
                        MessageKind::Text
                    } else {
                        MessageKind::ToolCall
                    };
                    let _ = self.db.add_message(&Message {
                        id: 0,
                        session_id: session,
                        message_role: role_name(message.message_role).to_owned(),
                        message_kind: kind,
                        speaker_name: message.tool_name.clone(),
                        message_content: message.message_content.clone(),
                        reasoning_content: message.reasoning_content.clone(),
                        message_tool_calls: serde_json::to_string(&message.tool_calls)
                            .unwrap_or_else(|_| "[]".to_owned()),
                        tool_call_id: message.tool_call_id.clone(),
                        token_usage: Some(usage),
                        model_id: self.model,
                        created_at: 0,
                    });
                }
                self.messages = self.db.messages(session).unwrap_or_default();
                self.steps.clear();
                self.reload();
            }
            JobResult::Action {
                kind,
                original,
                text,
                traces,
                ..
            } => {
                self.action_result = Some(ActionResult {
                    action_kind: kind,
                    original_text: original,
                    result_text: text,
                    trace_counts: traces,
                });
            }
            JobResult::Chronicled { .. } => self.reload(),
            JobResult::Memory { .. } | JobResult::Dreamed { .. } => {}
            JobResult::Approval { .. } | JobResult::Models { .. } | JobResult::Failed { .. } => {}
        }
    }

    /// 后台任务失败。
    pub fn on_job_failed(&mut self, job: JobTag, _error: &str) {
        match job {
            JobTag::Session(_) => {
                self.streaming.clear();
                self.reasoning.clear();
                self.steps.clear();
            }
            JobTag::Chapter(_) | JobTag::Provider(_) | JobTag::Global | JobTag::Files => {}
        }
    }

    /// 正文改动之后调用：记下时间，等停手够久了再自动保存。
    pub fn note_edit(&mut self) {
        self.autosave_pending = Some(now_ms());
    }

    /// 自动保存：正文停手 [`AUTOSAVE_IDLE_MS`] 之后写一次库。
    ///
    /// 返回这一帧是否真的存了。由界面每帧调用；界面层负责把失败原因弹出来。
    pub fn poll_autosave(&mut self) -> bool {
        let Some(changed_at) = self.autosave_pending else {
            return false;
        };
        if !self.dirty() {
            // 又改回原样了，不用存。
            self.autosave_pending = None;
            return false;
        }
        if now_ms() - changed_at < AUTOSAVE_IDLE_MS {
            return false;
        }
        self.autosave_pending = None;
        match self.save_chapter_inner() {
            Ok(true) => true,
            Ok(false) => false,
            Err(error) => {
                self.save_error = Some(format!("自动保存失败：{error}"));
                false
            }
        }
    }

    /// 按当前的导出选项组一个后台导出任务。
    pub fn export_job(&self, path: std::path::PathBuf) -> Option<Job> {
        Some(Job::Export {
            work: self.work.id,
            path,
            options: ExportOptions {
                export_format: self.export_format,
                number_style: self.export_number_style,
                heading_align: self.export_heading_align,
                include_body: self.export_include_body,
                include_outline: self.export_include_outline,
                include_documents: self.export_include_documents,
                include_story_outline: self.export_include_story_outline,
            },
        })
    }

    /// 是否有任务在跑。
    pub fn busy(&self) -> bool {
        self.session
            .is_some_and(|id| crate::runner::is_running(JobTag::Session(id)))
            || self
                .current
                .as_ref()
                .is_some_and(|chapter| crate::runner::is_running(JobTag::Chapter(chapter.id)))
    }

    /// 快捷动作正在跑：这一章上的动作任务在执行。
    pub fn acting(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|chapter| crate::runner::is_running(JobTag::Chapter(chapter.id)))
    }
}
