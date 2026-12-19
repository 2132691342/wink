//! 供应商、模型、用途槽位与智能体：这些都存在全局库里。

use serde::{Deserialize, Serialize};

use crate::Id;

/// 供应商使用的协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// `OpenAI` Chat Completions（多数国内与聚合服务都兼容）。
    #[default]
    OpenAi,
    /// Anthropic Messages。
    Anthropic,
    /// Google Gemini `generateContent`。
    Gemini,
    /// `OpenAI` Responses（Codex 等）。
    OpenAiResponses,
}

impl Protocol {
    /// 全部协议。
    pub const ALL: [Protocol; 4] = [
        Protocol::OpenAi,
        Protocol::Anthropic,
        Protocol::Gemini,
        Protocol::OpenAiResponses,
    ];

    /// 界面上显示的名字。
    pub fn label(self) -> &'static str {
        match self {
            Protocol::OpenAi => "OpenAI 兼容",
            Protocol::Anthropic => "Anthropic",
            Protocol::Gemini => "Gemini",
            Protocol::OpenAiResponses => "OpenAI Responses",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<Protocol> {
        Protocol::ALL.into_iter().find(|protocol| protocol.label() == text)
    }
}

/// 一个模型供应商：协议 + 接口地址 + 密钥。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    /// 标识。
    pub id: Id,
    /// 名称。
    pub provider_name: String,
    /// 协议。
    pub provider_protocol: Protocol,
    /// 接口根地址，如 `https://api.openai.com/v1`。
    pub provider_base_url: String,
    /// API Key。
    pub provider_api_key: String,
    /// 是否启用。
    pub is_enabled: bool,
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

/// 模型的能力。用于判断能不能调工具、能不能看图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ModelCaps {
    /// 支持工具调用。
    pub supports_tools: bool,
    /// 支持流式输出。
    pub supports_streaming: bool,
    /// 支持图片输入。
    pub supports_vision: bool,
    /// 支持推理强度参数。
    pub supports_reasoning: bool,
}

/// 一个模型。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    /// 标识。
    pub id: Id,
    /// 所属供应商。
    pub provider_id: Id,
    /// 供应商内的模型名（请求里发送的名字）。
    pub model_name: String,
    /// 界面上显示的名字。
    pub model_label: String,
    /// 能力。
    pub model_caps: ModelCaps,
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

/// 模型的用途槽位：不同的工作用不同的模型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    /// 主对话。
    Chat,
    /// 事实台账（写后事实提取）。
    Chronicler,
    /// 资料检索。
    Explorer,
    /// 审阅（剧情逻辑、人物一致性、世界规则）。
    Review,
    /// 文风润色（不改事实）。
    Polish,
    /// 长篇正文写作。
    Writer,
    /// 记忆整理（Dreaming）。
    Dream,
    /// 图像生成。
    Image,
}

impl Slot {
    /// 全部槽位，顺序即设置页的顺序。
    pub const ALL: [Slot; 8] = [
        Slot::Chat,
        Slot::Writer,
        Slot::Review,
        Slot::Polish,
        Slot::Chronicler,
        Slot::Explorer,
        Slot::Dream,
        Slot::Image,
    ];

    /// 存储用的名字。
    pub fn key(self) -> &'static str {
        match self {
            Slot::Chat => "chat",
            Slot::Chronicler => "chronicler",
            Slot::Explorer => "explorer",
            Slot::Review => "review",
            Slot::Polish => "polish",
            Slot::Writer => "writer",
            Slot::Dream => "dream",
            Slot::Image => "image",
        }
    }

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Slot::Chat => "主对话",
            Slot::Chronicler => "事实台账",
            Slot::Explorer => "资料检索",
            Slot::Review => "审阅",
            Slot::Polish => "文风润色",
            Slot::Writer => "正文写作",
            Slot::Dream => "记忆整理",
            Slot::Image => "图像生成",
        }
    }

    /// 槽位的用途说明。
    pub fn hint(self) -> &'static str {
        match self {
            Slot::Chat => "与你对话、调度工具的主模型",
            Slot::Chronicler => "章节定稿后提取硬事实，维护人物状态与连续性（预留）",
            Slot::Explorer => "联网搜索、抓取网页与内部资料检索（预留）",
            Slot::Review => "检查剧情逻辑、人物一致性、世界规则（预留）",
            Slot::Polish => "润色文风，不改动事实（预留）",
            Slot::Writer => "长篇正文写作，可批量委派多章（预留）",
            Slot::Dream => "整理记忆：合并重复、升级重要、移除过时",
            Slot::Image => "头像、场景图与封面（预留，尚未接入图像生成）",
        }
    }

    /// 按存储的名字取值。
    pub fn from_key(text: &str) -> Option<Slot> {
        Slot::ALL.into_iter().find(|slot| slot.key() == text)
    }
}

/// 一个槽位的配置：某个模型（或未设置）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotBinding {
    /// 槽位。
    pub slot_kind: Slot,
    /// 绑定的模型；`None` 表示跟随主对话。
    pub model_id: Option<Id>,
    /// 该用途是否启用（如图像生成可以整体关掉）。
    pub is_enabled: bool,
}

/// 智能体的作用范围。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// 全局（所有作品共用）。
    #[default]
    Global,
    /// 当前作品（同名时覆盖全局）。
    Work,
}

impl Scope {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Scope::Global => "全局",
            Scope::Work => "当前作品",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<Scope> {
        match text {
            "全局" => Some(Scope::Global),
            "当前作品" => Some(Scope::Work),
            _ => None,
        }
    }
}

/// 主笔智能体的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    /// 规划者：拆解任务、安排步骤。
    Planner,
    /// 写作者：产出正文。
    #[default]
    Writer,
    /// 画师：生成图像。
    Artist,
    /// 审阅者：检查与把关。
    Reviewer,
    /// 自定义。
    Custom,
}

impl AgentRole {
    /// 全部角色。
    pub const ALL: [AgentRole; 5] = [
        AgentRole::Planner,
        AgentRole::Writer,
        AgentRole::Artist,
        AgentRole::Reviewer,
        AgentRole::Custom,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            AgentRole::Planner => "规划者",
            AgentRole::Writer => "写作者",
            AgentRole::Artist => "画师",
            AgentRole::Reviewer => "审阅者",
            AgentRole::Custom => "自定义",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<AgentRole> {
        AgentRole::ALL.into_iter().find(|role| role.label() == text)
    }
}

/// 主笔智能体：负责与你对话并调度工具。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    /// 标识。
    pub id: Id,
    /// 作用范围。
    pub agent_scope: Scope,
    /// 所属作品（`scope` 为 [`Scope::Work`] 时）。
    pub work_id: Option<Id>,
    /// 名称。
    pub agent_name: String,
    /// 描述。
    pub agent_description: String,
    /// 系统提示。
    pub system_prompt: String,
    /// 角色。
    pub agent_role: AgentRole,
    /// 是否启用。
    pub is_enabled: bool,
    /// 指定的模型；`None` 表示沿用当前对话的模型。
    pub model_id: Option<Id>,
    /// 工具白名单；空表示允许全部。
    pub tool_allowlist: Vec<String>,
    /// 是否是内置智能体（可恢复默认，不可删除）。
    pub is_builtin: bool,
    /// 内置智能体的标识名（如 `orchestrator`）。
    pub agent_slug: String,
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

/// 作品级硬约束规则：每次对话都注入系统提示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRule {
    /// 标识。
    pub id: Id,
    /// 名称。
    pub rule_name: String,
    /// 内容。
    pub rule_content: String,
    /// 是否启用。
    pub is_enabled: bool,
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
