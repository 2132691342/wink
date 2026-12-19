# 测试：原则、场景与装置

## 原则

只测**长链路、复杂场景与不变量**，不测 getter、常量、简单分支或单个字段的读写。

一条测试对应一个业务域或一条主链路，从头走到尾：建作品、建章节、改正文、读回来、删掉，
中间该产生的副作用（快照、字数、审计字段、权限规则、导出文本）一并断言。
同类检查点写在同一个测试函数里，用行内注释分段，不拆成大量零碎用例或 `step_*` 函数——
这样查找测试、理解上下文和改一个小功能时跑验证都更快。

单点断言只保留在长链路内部真正重要的边界上，例如协议报文形状、权限优先级、解析失败
不改库、导出路径清洗。

## 放在哪

| 位置 | 放什么 | 为什么 |
| --- | --- | --- |
| `crates/*/tests/` | 走公开 API 的集成测试 | 只能看到 `pub` 接口，天然测外部行为 |
| `src/**/tests.rs` | 需要内部状态的测试 | 界面状态、后台任务这些 `pub(crate)` 的东西 |
| `src/**/*.rs` 的 `#[cfg(test)]` | 需要内部状态的界面与离屏渲染测试 | 书架筛选与 TXT 导入、引导校验、离屏渲染成 PNG |

## 各 crate 的测试

当前共 **14 个测试**：7 个测试文件（`tests/` 下 5 个 + `src` 下 2 个）与 3 个内联测试模块，
编译完成后全量运行只需数秒。

### `wink-core`

没有独立的测试文件。`wink-core` 是纯数据类型、枚举与文本工具，它的行为通过
`wink-store` 的落库读回、`wink-agent` 的技能解析与段落组装长期覆盖。

### `wink-store`

| 文件 | 测试 | 场景 |
| --- | --- | --- |
| `tests/store.rs` | `schema_and_work_lifecycle_flow` | 全局/作品库表清单与审计列、外键级联、唯一约束、迁移原子性与幂等；作品建库、书架筛选、集合、设置、删除文件；章节树、字数/张力、移动与级联删除；版本裁剪、回滚留快照、故事状态 |
| 同上 | `global_config_and_collaboration_flow` | 供应商 → 模型 → 槽位回退链 → 用量汇总；人格作品级覆盖与内置保护；权限规则替换语义；会话消息、规则、记忆去重、待办、灵感；技能安装冲突、升级历史、附件替换、撤销 |
| 同上 | `world_data_export_and_workflow_flow` | 大纲与节拍、人物档案、实体与关系清理、伏笔排序、文档树；导出格式/编号/范围与已删章节；工作流建改、节点重排与软删、运行记录追加与结束、整条删除级联 |

`tests/store.rs` 内联了临时库装置；迁移部分直接用裸 `rusqlite` 执行建表 SQL，验证的是
SQL 本身与迁移原子性，不经过 `Store` 包装。

### `wink-ai`

| 文件 | 测试 | 场景 |
| --- | --- | --- |
| `tests/gateway.rs` | `gateway_round_trip_flow` | OpenAI Chat / Anthropic / Gemini / Responses 四种协议的请求体、流式事件、工具调用拼装、整段响应与模型列表；本地 HTTP 服务验证流式/非流式、鉴权头、路径、用量合并、HTTP 与流内错误、取消；SSE 切分与容错 |

本地 HTTP 服务起在 `127.0.0.1:0`。客户端与服务端必须完整读完请求再回应，避免 Windows
上带着未读数据关闭连接发 RST。

### `wink-agent`

| 文件 | 测试 | 场景 |
| --- | --- | --- |
| `tests/runner.rs` | `tool_loop_and_permission_flow` | 普通回复、只读工具回传、写入审批三态（拒绝 / 本会话允许 / 全局拒绝规则）、工具错误回传、轮数上限、取消、无作品库、白名单、技能工具、用量记录、模型报错；权限判定、作用范围与具体程度优先级、审批落规则 |
| `tests/tool_chains.rs` | `chapter_tools_keep_revision_history_and_validate_arguments` | 工具注册表自洽；章节建卷建章、改正文留快照、分页读、回滚、参数与父子关系校验、删卷级联 |
| 同上 | `workflow_runs_outline_write_review_and_auto_fix_flow` | 自动化工作流全链路：素材注入、直接生成模式声明、章纲、逐章写作、审核通过/自动修订留快照、进度事件、运行记录、用量；失败、取消、无写作节点 |
| `tests/assistant.rs` | `prompt_memory_and_actions_flow` | 内置人格与技能自洽和幂等安装；提示组装与开关、白名单；记忆提取与整理整批校验；快捷动作提示与上下文截断；痕迹扫描、消痕验收与误报避免 |
| 同上 | `skill_pack_import_export_and_git_locations_flow` | 技能包解析与调用名、目录读取与附件限制、安装冲突与覆盖、导出回读与路径清洗、Git 地址解析 |

### `wink-app`

| 文件 | 测试 | 场景 |
| --- | --- | --- |
| `workspace/tests.rs` | `workspace_flows_cover_autosave_chat_actions_and_workflow` | 打开工作区、自动保存时机、切章保存、字数与版本、发送消息、任务结果落地、快捷动作、工作流新建/重排/运行进度/完成与失败 |
| `runner/tests.rs` | `history_pairs_tool_calls_and_drops_orphans` | 会话历史还原：丢掉空消息、成对发送工具调用与结果、丢弃中途取消落单的调用 |
| `library.rs` 内联 | `library_filter_and_txt_import_flow` | 书架筛选与搜索；TXT 卷/章标题识别、导入建树、正文归属、字数统计与错误文件 |
| `onboarding.rs` 内联 | `onboarding_saves_a_provider_only_when_the_form_is_complete` | 首次引导的空表单不落库、完整表单保存一次、同名不重复保存 |
| `shots.rs` 内联 | `every_screen_renders_to_a_png_with_the_indigo_palette` | 16 个界面离屏渲染成 PNG、主题配色、PNG 文件头与尺寸下限 |

界面测试不模拟鼠标，只测状态转换函数；「界面画出来没有」靠 `shots.rs` 离屏渲染成 PNG
再检查文件头与大小。

## 测试装置

| 装置 | 位置 | 用途 |
| --- | --- | --- |
| `TempStore` / `TempWork` | `wink-store/tests/store.rs` 内联 | 临时目录 + 全局库 / 作品库；`Drop` 时先关库再删目录 |
| `Fixture` | `wink-agent/tests/support/mod.rs` | 临时目录 + 全局库 + 作品库；可带一卷一章或为空 |
| `Scripted` | 同上 | 按剧本依次回复的假模型，实现 `ChatModel`，可记录请求、模拟供应商故障 |
| `saying(text)` | `wink-agent/tests/assistant.rs` | 固定回复的假模型 |

临时目录用进程号 + 原子计数器命名，避免同一进程里的并行测试互相抢库。Windows 上打开着
的文件删不掉，所以装置的 `Drop` 先把连接置空再删目录。

## 跑法

```bash
cargo test --workspace                    # 全部
cargo test -p wink-store                  # 单个 crate
cargo test -p wink-agent --test tool_chains  # 单个文件
cargo test --workspace revision           # 名字匹配
```

`wink --shot <目录>` 可以单独把界面渲染成 PNG，排查布局问题时比读断言快。

## 刻意不测的部分

- 单个工具的全部字段读写：由存储层长链路和工具链路覆盖，不逐个参数写小测试。
- 纯函数的边界分支：字数统计、排版、编号等随长链路间接验证，避免零碎断言分散定位。
- 真实鼠标轨迹与窗口系统交互：界面测试只覆盖状态转换与离屏渲染，视觉与交互在运行时检查。
