//! 技能、记忆、会话、消息、权限与用量：技能、记忆、会话与消息存在作品库，权限与用量存在全局库。

use serde::{Deserialize, Serialize};

use crate::{Id, chat::Usage};

use super::Scope;

/// 技能的一处变更来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillRevisionKind {
    /// 安装时的基线。
    #[default]
    Baseline,
    /// 安装。
    Install,
    /// 用户编辑。
    UserEdit,
    /// AI 编辑。
    AiEdit,
    /// 升级。
    Upgrade,
}

impl SkillRevisionKind {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            SkillRevisionKind::Baseline => "基线",
            SkillRevisionKind::Install => "安装",
            SkillRevisionKind::UserEdit => "用户编辑",
            SkillRevisionKind::AiEdit => "AI 编辑",
            SkillRevisionKind::Upgrade => "升级",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<SkillRevisionKind> {
        match text {
            "基线" => Some(SkillRevisionKind::Baseline),
            "安装" => Some(SkillRevisionKind::Install),
            "用户编辑" => Some(SkillRevisionKind::UserEdit),
            "AI 编辑" => Some(SkillRevisionKind::AiEdit),
            "升级" => Some(SkillRevisionKind::Upgrade),
            _ => None,
        }
    }
}

/// 技能附件的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    /// Markdown。
    #[default]
    Markdown,
    /// 纯文本。
    Text,
    /// JSON。
    Json,
    /// YAML。
    Yaml,
    /// CSV。
    Csv,
    /// XML。
    Xml,
}

impl ReferenceKind {
    /// 附件内容的 MIME 类型。
    pub fn mime(self) -> &'static str {
        match self {
            ReferenceKind::Markdown => "text/markdown",
            ReferenceKind::Text => "text/plain",
            ReferenceKind::Json => "application/json",
            ReferenceKind::Yaml => "application/yaml",
            ReferenceKind::Csv => "text/csv",
            ReferenceKind::Xml => "application/xml",
        }
    }

    /// 按文件扩展名判断种类。
    pub fn from_extension(file_name: &str) -> Option<ReferenceKind> {
        let ext = file_name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase())?;
        match ext.as_str() {
            "md" | "markdown" => Some(ReferenceKind::Markdown),
            "txt" => Some(ReferenceKind::Text),
            "json" => Some(ReferenceKind::Json),
            "yaml" | "yml" => Some(ReferenceKind::Yaml),
            "csv" => Some(ReferenceKind::Csv),
            "xml" => Some(ReferenceKind::Xml),
            _ => None,
        }
    }
}

/// 技能附件：按需读取的参考文件，不一次性进入上下文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillReference {
    /// 标识。
    pub id: Id,
    /// 所属技能。
    pub skill_id: Id,
    /// 文件名（`references/` 下的相对路径）。
    pub reference_path: String,
    /// 种类。
    pub reference_kind: ReferenceKind,
    /// 内容。
    pub reference_content: String,
    /// 内容字节数。
    pub reference_size: i64,
}

/// 一个技能包：`SKILL.md` 正文 + 附件。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    /// 标识。
    pub id: Id,
    /// 调用名：作品内唯一，也是智能体工具的有效名称。
    pub call_name: String,
    /// 显示名。
    pub skill_name: String,
    /// 何时使用（frontmatter 的 `when_to_use`）。
    pub when_to_use: String,
    /// 描述。
    pub skill_description: String,
    /// 分类。
    pub skill_category: String,
    /// `SKILL.md` 正文。
    pub skill_body: String,
    /// 附件。
    pub skill_references: Vec<SkillReference>,
    /// 是否启用。
    pub is_enabled: bool,
    /// 是否是内置技能。
    pub is_builtin: bool,
    /// 版本号。
    pub skill_version: i64,
    /// 是否已被撤销（撤销后运行时跳过）。
    pub is_revoked: bool,
    /// 来源（内置 / 本地目录 / Git 仓库地址）。
    pub skill_source: String,
    /// 安装时间，Unix 毫秒。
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

/// 技能的一次变更历史。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillRevision {
    /// 标识。
    pub id: Id,
    /// 所属技能。
    pub skill_id: Id,
    /// 变更种类。
    pub revision_kind: SkillRevisionKind,
    /// 当时的 `SKILL.md` 正文。
    pub revision_body: String,
    /// 当时的附件快照（路径 → 内容）。
    pub revision_files: Vec<(String, String)>,
    /// 变更时间，Unix 毫秒。
    pub created_at: i64,
}

/// 记忆的分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// 写作偏好。
    #[default]
    Preference,
    /// 事实。
    Fact,
    /// 已做的决定。
    Decision,
    /// 文风。
    Style,
    /// 世界观。
    World,
    /// 人物。
    Character,
}

impl MemoryKind {
    /// 全部分类。
    pub const ALL: [MemoryKind; 6] = [
        MemoryKind::Preference,
        MemoryKind::Fact,
        MemoryKind::Decision,
        MemoryKind::Style,
        MemoryKind::World,
        MemoryKind::Character,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            MemoryKind::Preference => "偏好",
            MemoryKind::Fact => "事实",
            MemoryKind::Decision => "决策",
            MemoryKind::Style => "文风",
            MemoryKind::World => "世界观",
            MemoryKind::Character => "人物",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<MemoryKind> {
        MemoryKind::ALL.into_iter().find(|kind| kind.label() == text)
    }
}

/// 记忆的优先级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryPriority {
    /// 核心：总是注入。
    #[default]
    Core,
    /// 上下文：按需注入。
    Context,
}

impl MemoryPriority {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            MemoryPriority::Core => "核心",
            MemoryPriority::Context => "上下文",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<MemoryPriority> {
        match text {
            "核心" => Some(MemoryPriority::Core),
            "上下文" => Some(MemoryPriority::Context),
            _ => None,
        }
    }
}

/// 一条记忆。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// 标识。
    pub id: Id,
    /// 作用范围。
    pub memory_scope: Scope,
    /// 所属作品。
    pub work_id: Option<Id>,
    /// 分类。
    pub memory_kind: MemoryKind,
    /// 优先级。
    pub memory_priority: MemoryPriority,
    /// 内容。
    pub memory_content: String,
    /// 来源会话。
    pub source_session_id: Option<Id>,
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

/// AI 会话的模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    /// 主对话。
    #[default]
    Chat,
    /// 独白：角色的内心活动。
    Monologue,
    /// 小剧场：多角色对手戏。
    Theater,
    /// 角色扮演：一对一。
    Roleplay,
    /// 记忆整理（Dreaming）。
    Dream,
}

impl SessionMode {
    /// 全部模式。
    pub const ALL: [SessionMode; 5] = [
        SessionMode::Chat,
        SessionMode::Monologue,
        SessionMode::Theater,
        SessionMode::Roleplay,
        SessionMode::Dream,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            SessionMode::Chat => "对话",
            SessionMode::Monologue => "独白",
            SessionMode::Theater => "小剧场",
            SessionMode::Roleplay => "角色扮演",
            SessionMode::Dream => "记忆整理",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<SessionMode> {
        SessionMode::ALL.into_iter().find(|mode| mode.label() == text)
    }
}

/// 一次 AI 会话。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// 标识。
    pub id: Id,
    /// 所属作品。
    pub work_id: Option<Id>,
    /// 标题。
    pub session_title: String,
    /// 模式。
    pub session_mode: SessionMode,
    /// 使用的智能体。
    pub agent_id: Option<Id>,
    /// 使用的模型。
    pub model_id: Option<Id>,
    /// 会话配置（角色、轮数等），JSON 对象。
    pub session_config: serde_json::Value,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
    /// 最后活跃时间，Unix 毫秒。
    pub updated_at: i64,
}

/// 消息的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageKind {
    /// 普通消息。
    #[default]
    Text,
    /// 工具调用。
    ToolCall,
    /// 工具结果。
    ToolResult,
    /// 提示（注入的上下文、压缩摘要）。
    Prompt,
    /// 错误。
    Error,
}

impl MessageKind {
    /// 存储用的名字。
    pub fn key(self) -> &'static str {
        match self {
            MessageKind::Text => "text",
            MessageKind::ToolCall => "tool_call",
            MessageKind::ToolResult => "tool_result",
            MessageKind::Prompt => "prompt",
            MessageKind::Error => "error",
        }
    }

    /// 按存储的名字取值。
    pub fn from_key(text: &str) -> Option<MessageKind> {
        match text {
            "text" => Some(MessageKind::Text),
            "tool_call" => Some(MessageKind::ToolCall),
            "tool_result" => Some(MessageKind::ToolResult),
            "prompt" => Some(MessageKind::Prompt),
            "error" => Some(MessageKind::Error),
            _ => None,
        }
    }
}

/// 会话中的一条消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// 标识。
    pub id: Id,
    /// 所属会话。
    pub session_id: Id,
    /// 作者（`user` / `assistant` / `system` / `tool`）。
    pub message_role: String,
    /// 种类。
    pub message_kind: MessageKind,
    /// 说话者的名字（专家名、角色名）。
    pub speaker_name: Option<String>,
    /// 正文。
    pub message_content: String,
    /// 思考内容。
    pub reasoning_content: Option<String>,
    /// 工具调用的 JSON 数组（`[{"id","name","arguments"}]`）。
    pub message_tool_calls: String,
    /// 工具结果对应的调用标识。
    pub tool_call_id: Option<String>,
    /// 本条消息的 token 用量，JSON。
    pub token_usage: Option<Usage>,
    /// 使用的模型。
    pub model_id: Option<Id>,
    /// 创建时间，Unix 毫秒。
    pub created_at: i64,
}

/// 一次模型调用的功能归类，用于用量统计的「按功能分布」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    /// 主对话。
    #[default]
    Chat,
    /// 助手（快捷动作、建议）。
    Assistant,
    /// 工作流。
    Workflow,
    /// 拆书。
    Breakdown,
    /// 角色扮演。
    Roleplay,
    /// 独白。
    Monologue,
    /// 小剧场。
    Theater,
    /// 记忆整理。
    Dream,
    /// 其他。
    Other,
}

impl Feature {
    /// 全部功能。
    pub const ALL: [Feature; 9] = [
        Feature::Chat,
        Feature::Assistant,
        Feature::Workflow,
        Feature::Breakdown,
        Feature::Roleplay,
        Feature::Monologue,
        Feature::Theater,
        Feature::Dream,
        Feature::Other,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Feature::Chat => "对话",
            Feature::Assistant => "助手",
            Feature::Workflow => "工作流",
            Feature::Breakdown => "拆书",
            Feature::Roleplay => "角色扮演",
            Feature::Monologue => "独白",
            Feature::Theater => "小剧场",
            Feature::Dream => "记忆整理",
            Feature::Other => "其他",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<Feature> {
        Feature::ALL.into_iter().find(|feature| feature.label() == text)
    }
}

/// 一次模型调用的用量记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageRecord {
    /// 标识。
    pub id: Id,
    /// 所属作品。
    pub work_id: Option<Id>,
    /// 所属会话。
    pub session_id: Option<Id>,
    /// 供应商。
    pub provider_id: Id,
    /// 模型。
    pub model_id: Id,
    /// 功能归类。
    pub usage_feature: Feature,
    /// 用量。
    pub token_usage: Usage,
    /// 记录时间，Unix 毫秒。
    pub created_at: i64,
}

/// 工具权限的三种决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// 允许。
    Allow,
    /// 每次询问。
    #[default]
    Ask,
    /// 拒绝。
    Deny,
}

impl Permission {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Permission::Allow => "允许",
            Permission::Ask => "询问",
            Permission::Deny => "拒绝",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<Permission> {
        match text {
            "允许" => Some(Permission::Allow),
            "询问" => Some(Permission::Ask),
            "拒绝" => Some(Permission::Deny),
            _ => None,
        }
    }
}

/// 权限的作用范围。更具体的范围优先。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionScope {
    /// 全局。
    #[default]
    Global,
    /// 某部作品。
    Work,
    /// 某次会话。
    Session,
    /// 仅这一次。
    Once,
}

impl PermissionScope {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            PermissionScope::Global => "全局",
            PermissionScope::Work => "作品",
            PermissionScope::Session => "会话",
            PermissionScope::Once => "仅这一次",
        }
    }

    /// 越具体数值越大。
    pub fn rank(self) -> u8 {
        match self {
            PermissionScope::Global => 0,
            PermissionScope::Work => 1,
            PermissionScope::Session => 2,
            PermissionScope::Once => 3,
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<PermissionScope> {
        match text {
            "全局" => Some(PermissionScope::Global),
            "作品" => Some(PermissionScope::Work),
            "会话" => Some(PermissionScope::Session),
            "仅这一次" => Some(PermissionScope::Once),
            _ => None,
        }
    }
}

/// 一条工具权限规则：某个工具的某个动作在某范围内如何处理。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPermission {
    /// 工具名（命名空间）。
    pub tool_name: String,
    /// 动作；`*` 表示该工具的全部动作。
    pub tool_action: String,
    /// 决定。
    pub permission_decision: Permission,
    /// 作用范围。
    pub permission_scope: PermissionScope,
    /// 范围内的对象（作品标识、会话标识）；全局为 `None`。
    pub permission_scope_id: Option<Id>,
}
