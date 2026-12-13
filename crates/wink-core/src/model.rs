//! 叙事数据：作品、章节树、大纲、人物、实体、关系、伏笔、设定文档、版本与故事状态。
//! 每个结构对应作品库（`works/<id>.sqlite`）里的一张表，字段名与列名一致；集合类的列（标签、
//! 别名等）以 JSON 文本存储，由 `wink-store` 负责转换。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Id;

/// 作品状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkStatus {
    /// 创作中。
    #[default]
    Drafting,
    /// 活跃（稳定更新）。
    Active,
    /// 已完本。
    Completed,
    /// 已放弃。
    Abandoned,
    /// 已归档。
    Archived,
}

impl WorkStatus {
    /// 全部状态，顺序即界面上的顺序。
    pub const ALL: [WorkStatus; 5] = [
        WorkStatus::Drafting,
        WorkStatus::Active,
        WorkStatus::Completed,
        WorkStatus::Abandoned,
        WorkStatus::Archived,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            WorkStatus::Drafting => "创作中",
            WorkStatus::Active => "活跃",
            WorkStatus::Completed => "已完本",
            WorkStatus::Abandoned => "已放弃",
            WorkStatus::Archived => "已归档",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<WorkStatus> {
        WorkStatus::ALL.into_iter().find(|status| status.label() == text)
    }
}

/// 作品来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkOrigin {
    /// 原创。
    #[default]
    Original,
    /// 改编。
    Adaptation,
    /// 续作。
    Sequel,
    /// 同人。
    Fanwork,
    /// 二创。
    Derivative,
    /// 资料（只作参考，不写作）。
    Reference,
}

impl WorkOrigin {
    /// 全部来源。
    pub const ALL: [WorkOrigin; 6] = [
        WorkOrigin::Original,
        WorkOrigin::Adaptation,
        WorkOrigin::Sequel,
        WorkOrigin::Fanwork,
        WorkOrigin::Derivative,
        WorkOrigin::Reference,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            WorkOrigin::Original => "原创",
            WorkOrigin::Adaptation => "改编",
            WorkOrigin::Sequel => "续作",
            WorkOrigin::Fanwork => "同人",
            WorkOrigin::Derivative => "二创",
            WorkOrigin::Reference => "资料",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<WorkOrigin> {
        WorkOrigin::ALL.into_iter().find(|origin| origin.label() == text)
    }
}

/// 一部作品（小说）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Work {
    /// 标识。
    pub id: Id,
    /// 书名。
    pub work_title: String,
    /// 作者名。
    pub author_name: String,
    /// 简介。
    pub work_synopsis: String,
    /// 状态。
    pub work_status: WorkStatus,
    /// 来源。
    pub work_origin: WorkOrigin,
    /// 分类（如「玄幻」「悬疑」）。
    pub work_category: String,
    /// 标签。
    pub work_tags: Vec<String>,
    /// 封面图片的路径。
    pub cover_path: Option<PathBuf>,
    /// 全书字数。
    pub word_count: i64,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 作品集合（书架分组）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    /// 标识。
    pub id: Id,
    /// 名称。
    pub collection_name: String,
    /// 排序序号。
    pub sort_order: i64,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 章节节点的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterKind {
    /// 卷：只含子节点。
    Volume,
    /// 章：正文所在。
    #[default]
    Chapter,
    /// 番外。
    Extra,
}

impl ChapterKind {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            ChapterKind::Volume => "卷",
            ChapterKind::Chapter => "章",
            ChapterKind::Extra => "番外",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<ChapterKind> {
        match text {
            "卷" => Some(ChapterKind::Volume),
            "章" => Some(ChapterKind::Chapter),
            "番外" => Some(ChapterKind::Extra),
            _ => None,
        }
    }
}

/// 章节的写作进度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterStatus {
    /// 只有大纲。
    Outline,
    /// 草稿。
    #[default]
    Draft,
    /// 已定稿。
    Done,
}

impl ChapterStatus {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            ChapterStatus::Outline => "大纲",
            ChapterStatus::Draft => "草稿",
            ChapterStatus::Done => "定稿",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<ChapterStatus> {
        match text {
            "大纲" => Some(ChapterStatus::Outline),
            "草稿" => Some(ChapterStatus::Draft),
            "定稿" => Some(ChapterStatus::Done),
            _ => None,
        }
    }
}

/// 章节树的一个节点：卷、章或番外。卷没有正文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chapter {
    /// 标识。
    pub id: Id,
    /// 父节点（卷）；顶层节点为 `None`。
    pub parent_id: Option<Id>,
    /// 在同一父节点下的排序序号。
    pub sort_order: i64,
    /// 种类。
    pub chapter_kind: ChapterKind,
    /// 标题。
    pub chapter_title: String,
    /// 章纲：本章要发生什么。
    pub chapter_outline: String,
    /// 细纲：写作时的补充说明。
    pub chapter_brief: String,
    /// 正文。
    pub chapter_content: String,
    /// 正文字数。
    pub word_count: i64,
    /// 张力值，0–10。
    pub chapter_tension: i64,
    /// 情绪（如「紧张」「温馨」）。
    pub chapter_emotion: String,
    /// 章节事件（有序列表，文本形式）。
    pub chapter_events: String,
    /// 写作进度。
    pub chapter_status: ChapterStatus,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 全书大纲：一部作品一份。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Outline {
    /// 核心前提。
    pub outline_premise: String,
    /// 主线目标。
    pub outline_goal: String,
    /// 核心冲突。
    pub outline_conflict: String,
    /// 赌注。
    pub outline_stakes: String,
    /// 结局兑现。
    pub outline_payoff: String,
    /// 备注。
    pub remark: String,
}

/// 时间线上的一个节拍。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beat {
    /// 标识。
    pub id: Id,
    /// 排序序号（时间顺序）。
    pub sort_order: i64,
    /// 时点（如「第 3 年冬」「第三卷开头」）。
    pub beat_timepoint: String,
    /// 关联章节。
    pub chapter_id: Option<Id>,
    /// 节拍目标。
    pub beat_goal: String,
    /// 障碍。
    pub beat_obstacle: String,
    /// 结果。
    pub beat_result: String,
    /// 预估章数。
    pub estimated_chapters: i64,
}

/// 带触发情境的行为标签。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BehaviorTag {
    /// 行为或性格标签。
    pub behavior_tag: String,
    /// 触发情境：什么时候会这样做。
    pub trigger_context: String,
}

/// 人物档案。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Character {
    /// 标识。
    pub id: Id,
    /// 姓名。
    pub character_name: String,
    /// 定位（主角 / 重要配角 / 配角 / 反派 / 路人）。
    pub character_role: String,
    /// 性别。
    pub character_gender: String,
    /// 身份。
    pub character_identity: String,
    /// 年龄。
    pub character_age: String,
    /// 动机。
    pub character_motive: String,
    /// 人物弧光。
    pub character_arc: String,
    /// 外貌。
    pub character_appearance: String,
    /// 生平。
    pub character_biography: String,
    /// 说话方式与习惯。
    pub character_speech: String,
    /// 性格。
    pub character_personality: String,
    /// 行为标签（含触发情境）。
    pub character_behavior_tags: Vec<BehaviorTag>,
    /// 故事状态：当前所在位置。
    pub current_location: String,
    /// 故事状态：伤势。
    pub current_injuries: String,
    /// 故事状态：持有物。
    pub current_possessions: String,
    /// 故事状态：能力。
    pub current_abilities: String,
    /// 故事状态：情绪。
    pub current_emotion: String,
    /// 故事状态：当前目标。
    pub current_goal: String,
    /// 故事状态：公开身份。
    pub public_identity: String,
    /// 故事状态：知情边界（知道什么、不知道什么）。
    pub knowledge_boundary: String,
    /// 别名与称号。
    pub character_aliases: Vec<String>,
    /// 群体标签（属于哪些势力、圈子）。
    pub character_groups: Vec<String>,
    /// 首次登场的章节。
    pub first_chapter_id: Option<Id>,
    /// 头像图片的路径。
    pub avatar_path: Option<PathBuf>,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 通用实体的种类。人物单独建模（见 [`Character`]），其余走 [`Entity`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// 人物。
    Character,
    /// 物品。
    Item,
    /// 势力。
    Faction,
    /// 生物。
    Creature,
    /// 技能。
    Skill,
    /// 地点。
    Location,
}

impl EntityKind {
    /// 全部种类，顺序即界面上的顺序。
    pub const ALL: [EntityKind; 6] = [
        EntityKind::Character,
        EntityKind::Item,
        EntityKind::Faction,
        EntityKind::Creature,
        EntityKind::Skill,
        EntityKind::Location,
    ];

    /// 存储用的名字。
    pub fn key(self) -> &'static str {
        match self {
            EntityKind::Character => "character",
            EntityKind::Item => "item",
            EntityKind::Faction => "faction",
            EntityKind::Creature => "creature",
            EntityKind::Skill => "skill",
            EntityKind::Location => "location",
        }
    }

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            EntityKind::Character => "人物",
            EntityKind::Item => "物品",
            EntityKind::Faction => "势力",
            EntityKind::Creature => "生物",
            EntityKind::Skill => "技能",
            EntityKind::Location => "地点",
        }
    }

    /// 按存储的名字取值。
    pub fn from_key(text: &str) -> Option<EntityKind> {
        EntityKind::ALL.into_iter().find(|kind| kind.key() == text)
    }
}

/// 指向一个实体的引用：种类加标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EntityRef {
    /// 种类。
    pub entity_kind: EntityKind,
    /// 标识。
    pub entity_id: Id,
}

impl EntityRef {
    /// 构造一个引用。
    pub fn new(entity_kind: EntityKind, entity_id: Id) -> EntityRef {
        EntityRef { entity_kind, entity_id }
    }
}

/// 通用实体：物品、势力、生物、技能、地点。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    /// 标识。
    pub id: Id,
    /// 种类（不含人物）。
    pub entity_kind: EntityKind,
    /// 名称。
    pub entity_name: String,
    /// 一句话摘要。
    pub entity_summary: String,
    /// 详细设定。
    pub entity_detail: String,
    /// 标签。
    pub entity_tags: Vec<String>,
    /// 父实体（地点层级：国 → 城 → 街巷）。
    pub parent_id: Option<Id>,
    /// 种类专属的字段（如技能的消耗、势力的首领），JSON 对象。
    pub entity_properties: serde_json::Value,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 两个实体之间的一条关系。关系带依据（`proof`）和证据位置（`evidence`），
/// 以便追溯「为什么认为他们是这样」。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    /// 标识。
    pub id: Id,
    /// 起点。
    pub source_ref: EntityRef,
    /// 终点。
    pub target_ref: EntityRef,
    /// 关系类型（如「师徒」「敌对」「持有」）。
    pub relation_name: String,
    /// 依据：这条关系的来源说明。
    pub relation_proof: String,
    /// 证据位置（章节、段落）。
    pub relation_evidence: String,
    /// 关系确立的章节。
    pub established_chapter_id: Option<Id>,
    /// 是否仍然生效；终止的关系保留记录。
    pub is_active: bool,
    /// 变更原因（最近一次修改）。
    pub change_reason: String,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 伏笔的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForeshadowStatus {
    /// 待埋：计划中。
    #[default]
    Pending,
    /// 已埋：正文里已经铺垫。
    Planted,
    /// 已兑：已经回收。
    Paid,
    /// 废弃。
    Dropped,
}

impl ForeshadowStatus {
    /// 全部状态，顺序即账本上的顺序。
    pub const ALL: [ForeshadowStatus; 4] = [
        ForeshadowStatus::Pending,
        ForeshadowStatus::Planted,
        ForeshadowStatus::Paid,
        ForeshadowStatus::Dropped,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            ForeshadowStatus::Pending => "待埋",
            ForeshadowStatus::Planted => "已埋",
            ForeshadowStatus::Paid => "已兑",
            ForeshadowStatus::Dropped => "废弃",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<ForeshadowStatus> {
        ForeshadowStatus::ALL.into_iter().find(|status| status.label() == text)
    }
}

/// 一条伏笔：铺垫在哪里、兑现在哪里。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Foreshadowing {
    /// 标识。
    pub id: Id,
    /// 名称。
    pub foreshadow_title: String,
    /// 铺垫内容。
    pub foreshadow_setup: String,
    /// 兑现内容。
    pub foreshadow_payoff: String,
    /// 铺垫所在章节。
    pub setup_chapter_id: Option<Id>,
    /// 兑现所在章节。
    pub payoff_chapter_id: Option<Id>,
    /// 状态。
    pub foreshadow_status: ForeshadowStatus,
    /// 备注。
    pub remark: String,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
}

/// 设定与素材文档树的一个节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// 标识。
    pub id: Id,
    /// 父文件夹。
    pub parent_id: Option<Id>,
    /// 在同一父节点下的排序序号。
    pub sort_order: i64,
    /// 是否是文件夹。
    pub is_folder: bool,
    /// 标题。
    pub document_title: String,
    /// 正文（Markdown）。
    pub document_content: String,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 一次章节保存的来源，写入版本历史。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeSource {
    /// 手动保存。
    #[default]
    Manual,
    /// 采纳 AI 的改动。
    Ai,
    /// 批量消痕。
    Humanize,
    /// 工作流节点写入。
    Workflow,
    /// 从历史版本恢复。
    Rollback,
    /// 导入。
    Import,
}

impl ChangeSource {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            ChangeSource::Manual => "手动保存",
            ChangeSource::Ai => "采纳 AI 变更",
            ChangeSource::Humanize => "批量消痕",
            ChangeSource::Workflow => "采纳工作流节点",
            ChangeSource::Rollback => "回滚",
            ChangeSource::Import => "导入",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<ChangeSource> {
        [
            ChangeSource::Manual,
            ChangeSource::Ai,
            ChangeSource::Humanize,
            ChangeSource::Workflow,
            ChangeSource::Rollback,
            ChangeSource::Import,
        ]
        .into_iter()
        .find(|source| source.label() == text)
    }
}

/// 章节的一个历史版本（快照）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revision {
    /// 标识。
    pub id: Id,
    /// 所属章节。
    pub chapter_id: Id,
    /// 当时的标题。
    pub revision_title: String,
    /// 当时的正文。
    pub revision_content: String,
    /// 保存来源。
    pub change_source: ChangeSource,
    /// 保存时间，Unix 毫秒。
    pub created_at: i64,
}

/// 故事进度快照：写完一章后由编年史者提取的硬事实，写作时作为「写前状态包」。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoryState {
    /// 标识。
    pub id: Id,
    /// 对应的章节（提取自哪一章）。
    pub chapter_id: Option<Id>,
    /// 一句话摘要。
    pub state_summary: String,
    /// 结构化内容：人物状态、关系变化、活跃伏笔、新增事实等，JSON 对象。
    pub state_payload: serde_json::Value,
    /// 提取时间，Unix 毫秒。
    pub created_at: i64,
}

/// 创作待办。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// 待办。
    #[default]
    Todo,
    /// 进行中。
    Doing,
    /// 已关闭。
    Done,
}

impl TaskStatus {
    /// 全部状态，顺序即看板上的顺序。
    pub const ALL: [TaskStatus; 3] = [TaskStatus::Todo, TaskStatus::Doing, TaskStatus::Done];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Todo => "待办",
            TaskStatus::Doing => "进行中",
            TaskStatus::Done => "已关闭",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<TaskStatus> {
        match text {
            "待办" => Some(TaskStatus::Todo),
            "进行中" => Some(TaskStatus::Doing),
            "已关闭" => Some(TaskStatus::Done),
            _ => None,
        }
    }
}

/// 待办的来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSource {
    /// 手动添加。
    #[default]
    Manual,
    /// 来自 AI 建议。
    Ai,
    /// 来自灵感。
    Tip,
}

impl TaskSource {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            TaskSource::Manual => "手动",
            TaskSource::Ai => "AI 建议",
            TaskSource::Tip => "灵感",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<TaskSource> {
        match text {
            "手动" => Some(TaskSource::Manual),
            "AI 建议" => Some(TaskSource::Ai),
            "灵感" => Some(TaskSource::Tip),
            _ => None,
        }
    }
}

/// 一条创作待办。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Task {
    /// 标识。
    pub id: Id,
    /// 绑定的作品；`None` 为全局待办。
    pub work_id: Option<Id>,
    /// 标题。
    pub task_title: String,
    /// 状态。
    pub task_status: TaskStatus,
    /// 来源。
    pub task_source: TaskSource,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 创建者。
    pub created_by: String,
    /// 最后修改时间，Unix 毫秒。
    pub updated_at: i64,
    /// 最后修改者。
    pub updated_by: String,
    /// 删除时间，Unix 毫秒；`None` 表示未删除。
    pub deleted_at: Option<i64>,
    /// 备注。
    pub remark: String,
}

/// 一条灵感。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tip {
    /// 标识。
    pub id: Id,
    /// 所属作品；`None` 为全局灵感。
    pub work_id: Option<Id>,
    /// 内容。
    pub tip_content: String,
    /// 记录时间，Unix 毫秒。
    pub created_at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_labels_round_trip() {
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
        assert_eq!(WorkStatus::from_label("连载中"), None);
    }

    #[test]
    fn enums_serialize_as_snake_case() {
        assert_eq!(serde_json::to_string(&WorkStatus::Completed).unwrap(), "\"completed\"");
        assert_eq!(serde_json::to_string(&EntityKind::Item).unwrap(), "\"item\"");
        let status: ForeshadowStatus = serde_json::from_str("\"paid\"").unwrap();
        assert_eq!(status, ForeshadowStatus::Paid);
    }
}
