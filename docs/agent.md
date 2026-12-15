# 智能体：工具循环、权限与提示组装

`wink-agent` 让模型在作品库里读、写、查。它不碰界面——进度通过 `RunEvent` 回调送给
调用方，谁在前面都一样。

```
prompt      组装系统提示
tools       模型可调用的工具与审批摘要
permission  工具权限与审批
runner      工具循环
actions     快捷动作与消痕
memory      记忆提取与整理
skills      技能包的导入与导出
builtin     内置的人格、提示片段与技能包
```

## 工具循环

`run_turn` 跑一轮用户输入：

```rust
run_turn(store, work, session_id, model, provider_id, model_id, config,
         history, cancel, responder, events, record_usage) -> Result<TurnOutput>
```

出错时返回 `Err`（存储、领域/模型网关、格式、读写四类）。

流程：

1. 组装工具集：内置工具 +（有作品库时）已装技能变成的工具，再按 `tool_allowlist` 收窄。
2. 循环，最多 `max_tool_rounds` 轮（默认 12，至少 1 轮）：
   - 取消标志置位 → 停，返回 `Stop::Cancelled`。
   - 调模型，流式增量转成 `RunEvent` 送出。
   - 记录用量（每次模型调用一条 `UsageRecord`）。
   - **回复里没有工具调用 → 结束**，返回最终回复。
   - 有工具调用 → 逐个处理，把结果作为 `tool` 消息加回消息，继续下一轮。
3. 轮数用尽 → `Stop::MaxRounds`。

`TurnOutput` 带着最终回复、新产生的消息、总用量、用过的工具名。`RunEvent` 包含
模型轮次开始、正文/思考增量、工具调用、工具开始/结束、审批请求、工具被拒与结束原因。

### 一个工具调用怎么处理

```
未知工具        → 回模型「没有名为 X 的工具」
参数不是 JSON   → 回模型「参数不是合法的 JSON，请重新发起这次调用」
权限判定        → Allow 直接做；Ask 发审批请求；Deny 回模型「用户拒绝了这次操作」
执行            → tools::execute(...)
```

这些失败都**不终止这一轮**，而是把错误变成文本回给模型，让它自己纠正。这是工具循环
能收敛的原因：模型看到「找不到章节 999」会改参数再试。

`tools_used` 只记真正进入执行阶段的工具。参数非法、工具不存在、被拒绝的都不算。
空参数串会当作 `{}` 处理。

### 没有作品库时

模型仍然可以请求工具，但工具不执行，只回一句「当前没有打开的作品，无法执行工具。
请直接回复，不要再请求工具」。这样在没有作品的场景下，模型不会空转。

## 工具

41 个内置工具，每个是「一个 `ToolDef` + 一个执行函数」。

`ToolDef` 带三样东西：

```rust
ToolDef {
    spec: ToolSpec,                       // 给模型看的名字、说明、参数 schema
    effect: Effect,                       // 只读 / 写入 / 删除——决定默认权限
    tool_summary: fn(&Value) -> String,   // 给人看的审批摘要
}
```

**审批摘要是界面上给用户看的一句话**，要说清楚要动什么。例如：

```
修改章节 7 的 标题、正文、张力
新建卷《第一卷》
记一条记忆：短句为主
```

### 参数命名的约定

- 业务字段带业务前缀：`chapter_title`、`outline_premise`、`memory_content`。
- 标识与路径类参数放最后：`chapter_id`、`entity_id`、`call_name`、`reference_path`。

这样模型看参数名就知道是哪个领域的字段，也方便生成审批摘要。

### 工具清单

| 领域 | 工具 |
| --- | --- |
| 章节 | `chapter_list`、`chapter_get`、`chapter_create`、`chapter_update`、`chapter_delete`、`chapter_revisions`、`chapter_restore` |
| 大纲 | `outline_get`、`outline_set`、`beat_upsert` |
| 人物 | `character_list`、`character_get`、`character_upsert`、`character_delete` |
| 实体 | `entity_list`、`entity_get`、`entity_upsert`、`entity_delete` |
| 关系 | `relation_list`、`relation_upsert`、`relation_delete` |
| 伏笔 | `foreshadow_list`、`foreshadow_upsert`、`foreshadow_delete` |
| 文档 | `document_list`、`document_get`、`document_upsert`、`document_delete` |
| 故事 | `story_state`、`story_state_add`、`rule_list` |
| 记忆 | `memory_list`、`memory_add` |
| 技能 | `skill_list`、`skill_reference_list`、`skill_reference_get`（加上每个技能的 `skill_<call_name>`） |
| 待办 | `task_create`、`task_list`、`task_update`、`tip_create` |
| 网页 | `web_fetch` |

### 章节正文怎么读

正文可能很长，所以 `chapter_get` 支持按字符分页：

```json
{ "chapter_id": 7, "read_offset": 0, "read_limit": 2000 }
```

返回里带 `content_total_chars` 与 `content_truncated`，模型知道自己读到了一半。
`without_content: true` 只拿元信息不拿正文。

### 改正文会留快照

`chapter_update` 修改正文且内容确实变化时，自动 `add_revision(ChangeSource::Ai)`。
所以模型改过什么都能回滚，回滚本身也会再留一份快照——回滚也能再回滚。
同时把 `updated_by` 记成 `agent`，用户在版本历史里能分辨哪一版是 AI 写的。
修改后还会刷新章节字数与作品总字数。

## 权限与审批

模型要动手之前，先决定是直接执行、询问还是拒绝。

```rust
Permission::Allow | Permission::Ask | Permission::Deny
PermissionScope::Global | Work | Session | Once
```

### 规则怎么匹配

一条规则要同时满足「工具名匹配」与「动作匹配」才算命中：

- 工具名：完全相同（`chapter_update`）或命名空间相同（`chapter`，取第一个下划线之前的部分）。
- 动作：完全相同（`chapter_update`）或 `*`（该工具的全部动作）。

命中之后计算**具体程度**（1–4；0 是不匹配的哨兵值）：

| 程度 | 含义 |
| --- | --- |
| 4 | 同名工具 + 指定动作 |
| 3 | 命名空间 + 指定动作 |
| 2 | 同名工具 + `*` |
| 1 | 命名空间 + `*` |

### 优先级

比较键是 `(作用范围, 具体程度)`。作用范围顺序是 **会话 > 作品 > 全局**
（`Once` 不落库，不参与匹配）。

键相同时取**更严格**的那条：拒绝 > 询问 > 放行。

所以「这一部作品里不许删章节，但全局允许」能表达清楚。

### 没有规则时

按工具的 `Effect` 决定：

- `Read` 且不是联网工具 → 放行。
- `Write` / `Destructive` → 询问。
- 联网工具（`web_fetch`）即使标成只读也**询问**——它会把内容发到外部。

### 审批怎么落库

界面上有五个选择：

| 选择 | 结果 |
| --- | --- |
| 拒绝 | 不执行，不记规则 |
| 仅这一次 | 允许执行，不记规则 |
| 本会话都允许 | 记一条 `Session` 范围的规则 |
| 本部作品都允许 | 记一条 `Work` 范围的规则 |
| 始终允许 | 记一条 `Global` 范围的规则 |

会话或作品没有标识时无处可记，退回「仅这一次」。审批通过后才会真正执行工具。

## 提示组装

系统提示是模型唯一的上下文来源，所以段落顺序与取舍都是有意定的：

```
1. 智能体人格          （有 system_prompt 才加）
2. 共享提示片段        核心规则 → 正文质量基线 → 写作手艺
3. 作品概况            书名、作者、分类、标签、简介、结构统计
4. 作品规则（硬约束）  只取启用的
5. 技能（AgentSkill）  只列索引：调用名、显示名、何时使用、附件数
6. 记忆                只注入核心记忆
7. 故事进度            最近 3 份快照
8. 事实仲裁            永远追加
```

各段之间空行分隔。

`PromptOptions` 控制取舍：

| 选项 | 场景 |
| --- | --- |
| `default()` | 完整对话 |
| `writing()` | 只要片段与规则，不要作品上下文 |
| `bare()` | 只要人格与仲裁 |

快捷动作不走这条路：它自己拼提示（共享片段 + 动作指令 + 作品规则），不使用
`PromptOptions`。

### 技能不注入正文

系统提示里只有技能的**索引**。模型判断任务匹配某个技能时，才调
`skill_<call_name>` 工具拿正文，再按需读附件：

```
skill_list            列出所有启用且未撤销的技能
skill_<call_name>     加载这个技能的正文，返回附件路径清单
skill_reference_list  列出附件
skill_reference_get   读一个附件
```

这样上下文里只有需要的那部分。技能正文可能很长，附件可能更长。

### 事实仲裁顺序

材料冲突时按这个顺序采信（靠前的为准）：

```
正文 → 写后事实提取（故事进度快照）→ 人物档案 → 设定与素材文档 → 伏笔账本 → 大纲
```

正文是最直接的证据；档案与设定是整理过的；大纲是最粗的规划。
并且：**发现冲突时不要擅自改写正文**——指出冲突，说明采信了哪一边、为什么。
这条规则永远追加，不管 `PromptOptions` 怎么设。

## 记忆

记忆分两级：

- **核心记忆**（`core`）：每次对话都注入系统提示。
- **上下文记忆**（`context`）：不注入，模型需要时用 `memory_list` 读。

### 提取

`memory::extract` 把对话渲染成文本（跳过工具消息、系统提示与空消息），交给模型，
模型回一个 JSON 数组：

```json
[{ "kind": "style", "priority": "core", "content": "短句为主" }]
```

逐条存进作品库。存储层按内容去重，重复记忆不新增。
模型回复允许包在代码块里或前后带说明，解析器会取出 JSON 数组。
模型给的内容不是约定格式 → **报错，一条都不动**。

### 整理

`memory::dream` 把全部记忆列成清单交给模型，模型回一组操作：

```json
[{ "op": "merge", "ids": [1, 2], "memory": { "kind": "style", "priority": "core", "content": "统一用短句" } },
  { "op": "update", "id": 3, "memory": { "kind": "style", "priority": "context", "content": "……" } },
  { "op": "remove", "id": 4 },
  { "op": "add", "memory": { "kind": "decision", "priority": "core", "content": "……" } }]
```

**先整批校验，再执行。** 有一条不合法（引用了不存在的记忆、合并少于两条、内容为空）
就整批放弃，记忆库原样不动。宁可什么都不改，也不能改坏一半。
空记忆库直接返回空报告，不调用模型。

返回的 `DreamReport` 报出新增、合并消失、修改、移除的条数。

## 技能包

技能包是一个目录：

```
SKILL.md          入口：YAML frontmatter + 正文
references/       附件：.md .markdown .txt .json .yaml .yml .csv .xml
```

frontmatter 里 `name` 必填，可带 `when_to_use`、`description`、`call_name`、
`metadata.category`、`metadata.version`。解析时兼容 BOM、CRLF、连字符字段名。

### 调用名

工具名只能用 ASCII 字母数字与 `-_`，所以中文技能名要转成调用名：

- 英文名 → 小写连字符：`Chapter Writing` → `chapter-writing`。
- 含非 ASCII（中文）→ 内容哈希：`章节写作` → `skill-<8 位十六进制>`。
- 显式给出的合法 `call_name` 优先，非法时退回自动生成。

**同一个显示名永远得到同一个调用名。** 这是硬要求：调用名是模型记住的工具名，
变了模型就找不到技能了。`wink-core::skill::call_name` 负责这件事。

### 导入

- **本地目录**：`from_dir(dir)` 读 `SKILL.md` 与 `references/`。附件只收文本格式，
  单个文件不超过 1 MB。
- **Git 仓库**：`from_git(repo, subdir)` 支持 GitHub / GitLab / Gitee / GitCode，
  只读公开仓库。仓库地址可以带分支：`https://github.com/owner/repo/tree/main`。
  附件通过各托管站的 API 列目录、raw 地址取内容。
- **一段文本**：`parse(source, origin)`。

### 导出

`export_to_dir(skill, dir)` 写出 `SKILL.md` 与 `references/`。附件文件名经过清洗，
只保留文件名部分，**不会写到目标目录之外**。

### 内置技能

9 个内置技能包，正文与附件以源码常量存在：

| 技能 | 附件 |
| --- | --- |
| 创作向导 | — |
| 章节写作 | `density.md`（密度与钩子） |
| 章节规划 | `hooks.md`（钩子写法） |
| 黄金三章 | `checklist.md`（黄金三章检查清单） |
| 人设设计 | `archetypes.md`（常见人物原型） |
| 世界观设定 | `four-layers.md`（四层揭示法） |
| 长篇连续性 | `state-pack.md`（故事状态快照的字段） |
| 去 AI 味 | `traces.md`（AI 痕迹对照表） |
| 文风仿写 | — |

安装到作品库时**不覆盖已存在的同名内置技能**——比的是调用名，所以用户改过的版本保留。

## 内置人格

6 个人格，各有分工：

| 标识 | 名字 | 干什么 |
| --- | --- | --- |
| `orchestrator` | 主笔 | 创意总监兼主笔：对话、读作品、写正文、用技能完成专业判断 |
| `writer` | 正文写手 | 只负责写正文：遵守视角与信息边界，直接写入目标章节 |
| `review` | 内容核验 | 核对因果、人物一致性、时间线、视角、世界规则 |
| `chronicler` | 编年史者 | 章节定稿后提取硬事实，维护人物状态、关系与连续性基线 |
| `style_polish` | 文风编辑 | 打磨文字、去 AI 味，不改事实 |
| `dreamer` | 洞察分析师 | 后台分析对话，输出连续性风险与项目机会 |

内置人格不能删，只能禁用；安装是幂等的，已存在的同 `agent_slug` 内置项不重复写。
作品级的同名人格覆盖全局的同名人格，所以「这一部作品用不同的主笔」能配置。

## 快捷动作与消痕

选中文字之后可以做的事：扩写、润色、续写、去 AI 味。

每个动作发一次模型请求，系统提示是共享片段 + 动作自己的指令 + 作品规则，
用户消息把上下文分块标出来：

```
【上文】  选中文字之前的内容（截到 1200 字，留尾部）
【选中】  选中的文字
【下文】  选中文字之后的内容（截到 800 字，留头部）
【要求】  动作的附加要求
```

上下文为空就不出这一段——当前界面只传选中的文字，所以实际只有「选中」与「要求」。
续写不需要「选中」，其余动作没有选中文本就拒绝。
模型只把文字放在流里、最终消息正文为空时，以流里收到的文本为准。

### 消痕（去 AI 味）

三步：

1. **本地扫描**：`scan(text)` 找出 AI 痕迹，共六类：

   | 类别 | 判据 |
   | --- | --- |
   | 破折号 | 连续的破折号算一处 |
   | 连接词 | 「与此同时」「因此」「总而言之」等 13 个 |
   | 惊喜词 | 「仿佛」「忽然」「竟然」「不禁」等 10 个 |
   | 套话 | 「值得一提的是」「眼中闪过一丝」等 13 个 |
   | 三段式 | 恰好三个短分句，长度相近，且共用同一个句式骨架字 |
   | 长句 | 超过 60 字 |

   三段式判据较严：「他站起来，走到门口，推开门」不算——三个分句没有共同骨架字；
   「他很冷，他很累，他很怕」算。同一位置同类痕迹会去重。

2. **定点改写**：把命中的句子（最多 40 条）连同上下文与强度说明交给模型改写；
   扫描干净的文本只让模型轻微顺句，不要大改。
3. **验收**：再扫一次，返回改写前后的痕迹数（`Humanized`）。

动作的结果**不改作品库**——以文本返回，由界面决定是否采纳（替换正文、追加到末尾、
复制或丢弃）。

## 优势与取舍

- 优势：工具循环把模型、权限与作品库解耦；失败回传模型而非中断，提高长链路成功率；
  提示分段可按场景开关；技能按需加载控制上下文体积；记忆整理整批校验避免半改坏。
- 取舍：每一轮工具调用都重新发完整上下文，token 消耗较高；工具结果直接进入对话，
  大段正文需要分页读取；没有并行执行工具调用，多个调用按顺序逐个处理；快捷动作与
  消痕不走完整工具循环，能力受提示词约束。
