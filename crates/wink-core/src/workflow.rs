//! 自动化工作流：把设定元素、人物、细节、规范与限制等节点组织成流水线，一次启动连续产出
//! 章纲、正文与审核结果。工作流与节点、运行记录都存放在作品库里。

use serde::{Deserialize, Serialize};

use crate::Id;

/// 工作流节点的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowNodeKind {
    /// 人物素材：把人物档案注入后续节点。
    Character,
    /// 设定元素：把物品、势力、地点等设定注入后续节点。
    Setting,
    /// 细节素材：把设定文档与补充细节注入后续节点。
    Detail,
    /// 写作规范：把作品规则与文风要求注入后续节点。
    Rule,
    /// 限制条件：必须遵守的硬性限制。
    Constraint,
    /// 章纲规划：生成若干章的标题与章纲。
    Outline,
    /// 正文写作：按章纲逐章写出正文。
    #[default]
    Write,
    /// 内容审核：检查已写章节，可选自动修订。
    Review,
}

impl WorkflowNodeKind {
    /// 全部种类，顺序即「添加节点」时的顺序。
    pub const ALL: [WorkflowNodeKind; 8] = [
        WorkflowNodeKind::Character,
        WorkflowNodeKind::Setting,
        WorkflowNodeKind::Detail,
        WorkflowNodeKind::Rule,
        WorkflowNodeKind::Constraint,
        WorkflowNodeKind::Outline,
        WorkflowNodeKind::Write,
        WorkflowNodeKind::Review,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            WorkflowNodeKind::Character => "人物素材",
            WorkflowNodeKind::Setting => "设定元素",
            WorkflowNodeKind::Detail => "细节素材",
            WorkflowNodeKind::Rule => "写作规范",
            WorkflowNodeKind::Constraint => "限制条件",
            WorkflowNodeKind::Outline => "章纲规划",
            WorkflowNodeKind::Write => "正文写作",
            WorkflowNodeKind::Review => "内容审核",
        }
    }

    /// 简短名称，用在节点卡片与徽标上。
    pub fn short_label(self) -> &'static str {
        match self {
            WorkflowNodeKind::Character => "人物",
            WorkflowNodeKind::Setting => "设定",
            WorkflowNodeKind::Detail => "细节",
            WorkflowNodeKind::Rule => "规范",
            WorkflowNodeKind::Constraint => "限制",
            WorkflowNodeKind::Outline => "章纲",
            WorkflowNodeKind::Write => "写作",
            WorkflowNodeKind::Review => "审核",
        }
    }

    /// 一句话说明。
    pub fn hint(self) -> &'static str {
        match self {
            WorkflowNodeKind::Character => "读取人物档案（动机、性格、说话方式、信息边界）作为后续节点的素材。",
            WorkflowNodeKind::Setting => "读取物品、势力、生物、技能、地点等设定作为后续节点的素材。",
            WorkflowNodeKind::Detail => "读取设定文档与补充说明，把细节素材交给后续节点。",
            WorkflowNodeKind::Rule => "读取作品规则与写作规范，要求后续节点遵守。",
            WorkflowNodeKind::Constraint => "写明必须遵守的限制，如视角、字数、禁用内容。",
            WorkflowNodeKind::Outline => "调用模型规划接下来若干章的标题与章纲，写入章节树。",
            WorkflowNodeKind::Write => "调用模型按章纲逐章写出正文，自动留版本快照。",
            WorkflowNodeKind::Review => "检查本次写出的章节；打开自动修订时会把问题章节改好。",
        }
    }

    /// 是否是素材类节点（不调用模型，只收集上下文）。
    pub fn is_material(self) -> bool {
        matches!(
            self,
            WorkflowNodeKind::Character
                | WorkflowNodeKind::Setting
                | WorkflowNodeKind::Detail
                | WorkflowNodeKind::Rule
                | WorkflowNodeKind::Constraint
        )
    }

    /// 存储用的名字。
    pub fn key(self) -> &'static str {
        match self {
            WorkflowNodeKind::Character => "character",
            WorkflowNodeKind::Setting => "setting",
            WorkflowNodeKind::Detail => "detail",
            WorkflowNodeKind::Rule => "rule",
            WorkflowNodeKind::Constraint => "constraint",
            WorkflowNodeKind::Outline => "outline",
            WorkflowNodeKind::Write => "write",
            WorkflowNodeKind::Review => "review",
        }
    }

    /// 按存储的名字取值。
    pub fn from_key(text: &str) -> Option<WorkflowNodeKind> {
        WorkflowNodeKind::ALL.into_iter().find(|kind| kind.key() == text)
    }
}

/// 一次工作流运行的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowRunStatus {
    /// 正在运行。
    #[default]
    Running,
    /// 已完成。
    Completed,
    /// 失败。
    Failed,
    /// 已取消。
    Cancelled,
}

impl WorkflowRunStatus {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            WorkflowRunStatus::Running => "运行中",
            WorkflowRunStatus::Completed => "已完成",
            WorkflowRunStatus::Failed => "失败",
            WorkflowRunStatus::Cancelled => "已取消",
        }
    }

    /// 按存储的名字取值。
    pub fn from_key(text: &str) -> Option<WorkflowRunStatus> {
        match text {
            "running" => Some(WorkflowRunStatus::Running),
            "completed" => Some(WorkflowRunStatus::Completed),
            "failed" => Some(WorkflowRunStatus::Failed),
            "cancelled" => Some(WorkflowRunStatus::Cancelled),
            _ => None,
        }
    }
}

/// 一条自动化工作流。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workflow {
    /// 标识。
    pub id: Id,
    /// 名称。
    pub workflow_name: String,
    /// 说明。
    pub workflow_description: String,
    /// 本次计划产出的章节数。
    pub target_chapter_count: i64,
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

/// 工作流里的一个节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowNode {
    /// 标识。
    pub id: Id,
    /// 所属工作流。
    pub workflow_id: Id,
    /// 排序序号（执行顺序）。
    pub sort_order: i64,
    /// 节点种类。
    pub node_kind: WorkflowNodeKind,
    /// 节点标题。
    pub node_title: String,
    /// 节点内容：素材节点的补充说明，或生成节点的额外要求。
    pub node_content: String,
    /// 正文写作节点每章的目标字数（其他节点忽略）。
    pub node_word_count: i64,
    /// 审核节点发现问题时是否自动修订（其他节点忽略）。
    pub is_auto_fix: bool,
    /// 是否启用。
    pub is_enabled: bool,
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

/// 一次工作流运行的记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRun {
    /// 标识。
    pub id: Id,
    /// 所属工作流。
    pub workflow_id: Id,
    /// 运行状态。
    pub run_status: WorkflowRunStatus,
    /// 运行摘要：每一步做了什么、结果如何。
    pub run_summary: String,
    /// 开始时间，Unix 毫秒。
    pub started_at: i64,
    /// 结束时间，Unix 毫秒；还在运行时为 `None`。
    pub finished_at: Option<i64>,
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
