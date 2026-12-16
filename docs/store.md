# 数据层：库结构、软删除与迁移

`wink-store` 负责把 `wink-core` 的结构体落进 SQLite。全部写操作走参数化语句，
没有字符串拼接的 SQL；所有枚举与 JSON 列都在这一层统一转换。

## 两个入口

```rust
Store::open(paths)        // 全局库：作品、集合、供应商、模型、槽位、智能体、权限、用量、设置
Store::open_work(id)      // 作品库：某一部作品的全部内容
```

`Store` 既是全局库的句柄，也是打开作品库的工厂。`Store::open_work` 先确认作品存在，
再打开（或创建）`works/<id>.sqlite` 并迁移到最新结构。

作品库用 `WorkDb`：它除了连接还带着 `work_id`，所以读行时能直接把 `work_id`
注入到结构体里——表里并不存这一列。`WorkDb::connection()` 暴露底层连接给备份、
完整性检查等只读场景。

## 表清单

**全局库**（11 张表）

| 表 | 存什么 |
| --- | --- |
| `works` | 作品元数据：书名、作者、简介、状态、来源、分类、标签、封面路径、字数 |
| `collections` / `collection_members` | 书架集合与成员 |
| `providers` | 供应商：名字、协议、接口地址、API Key、启用状态 |
| `models` | 模型：归属供应商、模型名、显示名、能力标记 |
| `slots` | 用途槽位绑到哪个模型、是否启用 |
| `agents` | 智能体人格：作用域、作品、系统提示、角色、模型、工具白名单、内置标识 |
| `tool_permissions` | 工具权限规则：工具名、动作、决定、作用范围、范围标识 |
| `usage_records` | 用量记录：作品、会话、供应商、模型、功能、token |
| `settings` / `app_state` | 两张同构的键值表：用户配置与界面状态 |

**作品库**（22 张表）

| 表 | 存什么 |
| --- | --- |
| `outline` | 全书大纲（单行表，`id = 1`） |
| `beats` | 时间线节拍 |
| `chapters` | 章节树：`parent_id` 自引用，`chapter_kind` 区分卷 / 章 / 番外 |
| `characters` | 人物档案：动机、弧光、别名、行为标签、知情边界、八个当前状态字段 |
| `entities` | 通用实体：物品、势力、生物、技能、地点；种类专属字段放在 `entity_properties` |
| `relations` | 实体之间的关系：两端、名称、依据、证据位置、是否有效、变更原因 |
| `foreshadowings` | 伏笔账本：铺垫位置、兑现位置、状态 |
| `documents` | 设定与素材文档树：`parent_id` 自引用，`is_folder` 区分文件夹 |
| `revisions` | 章节版本快照：标题、正文、来源、时间 |
| `story_states` | 故事进度快照（只追加） |
| `sessions` / `messages` | AI 会话与消息 |
| `agent_rules` | 作品级硬约束规则 |
| `skills` / `skill_references` / `skill_revisions` | 技能包：正文、附件、变更历史 |
| `memories` | 作品级记忆 |
| `tasks` / `tips` | 创作待办与灵感 |
| `workflows` / `workflow_nodes` / `workflow_runs` | 自动化工作流：流程、节点（人物 / 设定 / 细节 / 规范 / 限制 / 章纲 / 写作 / 审核）与运行记录 |

人物**不在** `entities` 表里。`EntityKind::Character` 存在，但它是给关系用的端点标记：
关系的两端可以是人物或任意实体，所以 `entity_name` 查名字时要分流到 `characters` 表。

## 字段名与列名一一对应

`wink-core` 的结构体字段名就是列名。存储层有统一的审计字段读取点：

```
created_at / created_by / updated_at / updated_by / deleted_at / remark
```

`Audit::read(row)` 一次性读出 `created_by`、`updated_by`、`deleted_at`、`remark`，
所以每张带审计列的表的 `read_*` 函数不会漏字段。

**不是每张表都带这六个列。** 带全套的是有独立生命周期的业务对象：作品、集合、
供应商、模型、智能体、章节、人物、实体、关系、伏笔、文档、技能、记忆、规则、节拍、
大纲、故事状态、待办、灵感、工作流、工作流节点、工作流运行。其余按需要取舍：

| 表 | 只有 | 为什么 |
| --- | --- | --- |
| `sessions` | `created_at` / `updated_at` | 会话是硬删除，没有软删可记 |
| `messages`、`revisions`、`skill_revisions`、`usage_records` | `created_at` | 只追加，写入后不再修改 |
| `skill_references` | 无 | 随技能一起整体替换 |
| `collection_members`、`slots`、`tool_permissions` | 无 | 关联与配置，没有「谁改的」的意义 |
| `settings`、`app_state` | 无 | 两张键值表 |

`created_by` / `updated_by` 记的是**改动来源**，不是用户账号——wink 没有登录。
取值来自 `wink_core::Actor`：

| 值 | 含义 |
| --- | --- |
| `user` | 用户手动操作 |
| `agent` | AI 智能体写入 |
| `import` | 从外部导入 |
| `rollback` | 从历史版本恢复 |
| `workflow` | 自动化工作流写入 |

新建与手动保存写 `user`，AI 通过工具改稿写 `agent`，回滚写 `rollback`。
这一列的意义在于：AI 改过的章节，用户在版本历史里能一眼分辨出来。

`updated_at` 由存储层强制写成当前时间，调用方传的值不算数——时间戳只有一个来源。

## 软删除与硬删除

大部分表用软删除：删的时候写 `deleted_at`，查询统一加 `WHERE deleted_at IS NULL`。

**软删除**：作品（同时删作品库文件）、供应商（连带模型并清空槽位）、模型（清空槽位）、
智能体、章节（连带直接子章节）、人物（连带其关系）、实体（连带其关系，子实体的
`parent_id` 置空）、关系、伏笔、文档（连带直接子文档）、技能（附件与历史保留）、
记忆、规则、节拍、待办、灵感、工作流（连带隐藏节点与运行记录）。

**硬删除**（各有理由）：

| 对象 | 理由 |
| --- | --- |
| 集合 `collections` | 纯分组，留着只会在书架上留一个看不见的空壳 |
| 会话 `sessions` | 聊天记录不回收；`messages` 由外键级联 |
| 作品库文件 | 一部作品可能几百 MB，留着占地方；全局库里的行是软删的 |

删除章节、文档时只连带处理**直接**子节点。这是当前的行为：卷下面只有章、章下面
没有子节点，文件夹下面通常是文档，所以实际使用够用；更深的层级不会被递归隐藏。

## 迁移

每个库有一张自己的 `schema_migrations(version, applied_at)`，记录已执行的序号。
全局库与作品库各自从 1 开始编号，互不干扰。

当前作品库有三版迁移，全局库有两版：

| 序号 | 库 | 内容 |
| --- | --- | --- |
| 1 | 两个库 | 建表 |
| 2 | 两个库 | 给每张表补 `created_by` / `updated_by` / `deleted_at` / `remark` 等审计列，并把 `created_at = 0` 的历史行回填 |
| 3 | 作品库 | 自动化工作流的 `workflows`、`workflow_nodes`、`workflow_runs` 三张表 |

**迁移是全有或全无的**：所有待执行的迁移放在同一个事务里，任何一条失败就整体回滚，
库保持在上一个版本。

事务用 `Immediate` 立刻拿写锁，并在锁内**重新读一次**已执行序号。这样两个进程同时
打开同一个库时，后到的那个会看到前一个已经做完，不会重复建列。

改结构的方式是追加一版新序号的迁移，已有的迁移不动。

## JSON 列

列表类的列（标签、别名等）以 JSON 文本存取：

| 列 | 类型 |
| --- | --- |
| `works.work_tags`、`agents.tool_allowlist` | `Vec<String>` |
| `characters.character_aliases`、`character_groups`、`entities.entity_tags` | `Vec<String>` |
| `characters.character_behavior_tags` | `Vec<BehaviorTag>`（对象数组） |
| `entities.entity_properties` | 种类专属字段的对象 |
| `sessions.session_config`、`story_states.state_payload` | JSON 对象 |
| `messages.token_usage` | 用量对象，可空 |
| `messages.message_tool_calls` | 工具调用数组的文本 |
| `skill_revisions.revision_files` | `[(路径, 内容)]` |

约定只有一条：**读的时候 NULL 与空串读成空值，写的时候一定写合法 JSON**。
写失败时降级成 `"[]"`、`"null"` 或 `"{}"`，不让一次序列化失败毁掉整行数据。
读取时无法解析的列返回 `Error::Data`，不会静默丢数据。

## 枚举怎么存

枚举以 serde 的 `snake_case` 文本存列（`drafting`、`open_ai`、`pending`），
用 `enum_text`（序列化后去引号）写、`enum_from`（反序列化时包引号）读。

注意有两套名字，别混：

- `label()` 是**界面上显示的中文名**，只给 UI 用。多数枚举有配套的 `from_label()`。
- `key()` / `from_key()` 是**数据库里存的值**。`Slot`、`EntityKind`、`MessageKind`
  用这一套——键是英文的（`chat`、`item`、`text`），跟界面上的中文名不是一回事。
  `MessageKind` 只有键，没有中文名。

## 业务规则沉在存储层

有些规则必须在存储层生效，不然从不同入口改会得出不同结果：

- 章节字数由存储层重算（`wink_core::text::stats(content).words()`），调用方传的值不算数。
- 章节张力值夹在 0–10。
- 节拍的估算章数不小于 0。
- 记忆按内容去重：重复内容不新增，返回 `None`。
- 记忆的来源会话不存在时留空，而不是拒绝这条记忆。
- 版本裁剪至少留一条；回滚前先保存当前正文为一份「回滚」快照。
- 导出时用已访问集合防止文档树成环，避免死循环。
- 技能按调用名唯一；同名再次安装默认报错，只有 `overwrite = true` 才升级并记录历史。
- 内置智能体与内置技能不能删除，只能禁用；内置智能体按 `is_builtin && agent_slug` 判重。
- 删除供应商时连带软删除其模型并清空槽位绑定；删除模型时清空对应槽位绑定。
- 槽位解析：未绑定或已停用的槽位回退到主对话模型；主对话没有配置时返回 `None`。
- 工作流目标章数夹在 1–999；写作节点目标字数夹在 100–50000；节点重排按给定顺序
  重写 `sort_order`，不在列表里的节点保持原位；运行摘要追加式写入，运行结束时补状态与结束时间。

## 导出

`WorkDb::export(options)` 只读作品库，按选项生成纯文本或 Markdown：

- 卷、章、番外分别编号；换卷时章号归零。
- 支持中文数字、阿拉伯数字或不编号；纯文本可居中或顶格。
- 可选包含正文、章纲、设定文档与全书大纲。
- 已删除的章节不参与导出。
- 返回 `ExportResult { export_text, chapter_count, word_count }`。

## 错误

存储层有自己的错误类型，不用 `wink_core::Error`：

```rust
Error::Sqlite(rusqlite::Error)   // SQLite 的错误
Error::Data(String)              // 列内容无法解析（JSON、枚举名），或业务约束失败
Error::Io(std::io::Error)        // 文件系统错误
```

`Data` 单独一类，是为了区分「数据库坏了」和「某一行的内容不对」。
行读取函数通过 `conv()` 把存储层错误转成 `rusqlite` 的转换错误，才能直接用 `?`。

## 连接设置

每次开连接都设一遍：

```sql
PRAGMA foreign_keys = ON;
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
```

外键生效是级联删除与 `SET NULL` 能生效的前提。WAL 让读写不互相阻塞，
`synchronous = NORMAL` 是「断电可能丢最后一次事务」的档位，对本地写作工具够用。
写事务的行为是 `Immediate`：一上来就拿写锁，串行化写。

忙等待 5 秒，所以两个进程同时写同一个库时，第二个会等第一个而不是立刻报错。
`Store::in_memory` 用内存连接做测试，但作品库仍落在 `paths` 指定的目录下。

## 优势与取舍

- 优势：一作品一库让备份、导出、删除与损坏隔离都以作品为单位；参数化 SQL 与统一
  审计读取点减少重复和漏字段；迁移事务化与写锁内重读避免并发建列。
- 取舍：跨作品统计（如全库字数、记忆整理）需要遍历多个库；软删除只隐藏记录，文件
  体积不会自动回收；没有触发器，业务规则靠存储层函数保证，绕过存储层直接写 SQL
  会破坏不变量。
