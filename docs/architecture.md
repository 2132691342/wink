# 整体架构与数据流

## 分层

六个 crate，依赖是单向的，没有环：

```
wink-core   领域模型与纯文本工具
    ↑
wink-store  SQLite 存储
    ↑
wink-ai     BYOK 模型网关
    ↑
wink-agent  智能体
    ↑
wink-app    界面
    ↑
wink        可执行文件入口
```

每一层只做一件事，越界的事推给下一层：

| crate | 做什么 | 不做什么 |
| --- | --- | --- |
| `wink-core` | 定义数据结构与纯函数：作品、章节、人物、会话、工具定义；中文统计与排版；`SKILL.md` 解析 | 不碰文件、不碰网络、不碰界面 |
| `wink-store` | 把 `wink-core` 的结构体落进 SQLite，提供读写接口 | 不联网、不解析提示词 |
| `wink-ai` | 把 `wink-core::chat` 的请求翻译成各家协议，读流并还原成统一事件 | 不知道「工具」的业务含义，不知道作品库长什么样 |
| `wink-agent` | 组装提示词、编排工具循环、判定权限、提取与整理记忆、加载技能包 | 不碰界面；进度通过回调送给调用方 |
| `wink-app` | 把上面的东西画出来，并把用户的动作转成后台任务 | 不直接调模型，全部走 `wink-agent` |
| `wink` | `main` 函数，转发到 `wink-app::run()` | — |

`wink-core` 是所有层之间的契约：字段名、枚举取值、报文形状都定在这里。改动那里的
一个类型，要连着看六个 crate。

## 一次对话的完整链路

用户在工作区输入一句话，按下发送：

```
用户输入
   │
   ▼
wink-app: workspace.send(prompt)
   │  ①先把用户消息写进作品库的会话表
   │  ②返回 Job::Chat{work, session, agent, model, allowlist}
   ▼
wink-app: runner::start(job)
   │  开一个后台线程；线程里自己再开一个 Store（不是复用界面线程的连接）
   ▼
wink-agent: run_turn(...)
   │
   ├─ prompt::assemble(...)      组系统提示：人格 + 片段 + 作品概况 + 规则 + 技能索引 + 核心记忆 + 故事状态 + 仲裁顺序
   ├─ tools::all() + tools::skill_tools(...)   列出可用工具
   ├─ prompt::filter_tools(...)  按白名单收窄
   │
   └─ 循环（最多 max_tool_rounds 轮，默认 12）：
        │
        ├─ model.stream(request, cancel, sink)      → wink-ai → 供应商
        │     流式增量转成 RunEvent 送给界面
        │     工具调用在参数拼齐后整条送出
        │
        ├─ 回复里没有工具调用？ → 结束，返回最终回复
        │
        └─ 有工具调用？逐个处理：
              permission::resolve(rules, def, work_id, session_id)
                 │  Allow → 直接执行
                 │  Ask   → 发 RunEvent::Approval，等界面回话
                 │  Deny  → 不执行
              tools::execute(name, args, ctx)   → 写作品库
              把工具结果作为 tool 消息加回 messages，继续下一轮
   │
   ▼
wink-app: JobResult::Chat{reply, messages, usage, tools}
   │  消息写进会话表，用量写进全局库的用量表
   ▼
界面：AI 面板里多出一条回复
```

关键点：

- **工具结果回到模型，模型据此继续。** 一次「接着往下写」可能读三次章节、查一次
  人物档案，才写出正文。这是工具循环的意义。
- **工具失败不终止这一轮。** 找不到章节、参数不是合法 JSON，错误都变成文本回给模型，
  让它自己纠正。
- **用量按次记录。** 每一轮模型调用都往 `usage_records` 写一条，设置页按功能汇总。

## 后台任务模型

界面是单线程的，模型调用会卡住几秒到几分钟。所以所有耗时的活儿都放到后台线程：

```
界面线程                          后台线程（每个任务一个）
────────                          ──────────────────────
click → runner::start(Job)
                                  ① 打开自己的 Store 连接
                                  ② 调 wink-agent / wink-ai
                                  ③ deliver(JobResult) → mpsc 通道
                                  ④ waker.wake() 唤醒界面
App::update()  ←── Waker ─────────┘
   └─ drain_jobs() → apply(JobResult) → workspace.on_job_result(..)
```

任务种类（`runner::Job`）：对话、快捷动作、写后事实提取、记忆提取、记忆整理、
拉取模型列表。每种任务有一个 `JobTag`，取消标志按 tag 记，所以「停止」只会停掉当前这件事。

审批是唯一需要界面回话的后台动作：`ChannelResponder` 开一条通道把审批请求送给界面，
界面显示卡片，用户选完把决定送回后台。界面已经关闭时按拒绝处理。

## 界面怎么画的

`wink-app` 用 CPUI 的即时模式：每一帧都把整个界面重新声明一遍，没有保留的控件树。

```
Wink: cpui::App
   ui(&mut self, ui)      每帧完整重画：顶栏 + （书架 | 工作区 | 设置）+ 对话框
   update(&mut self, app)  空闲时轮询：排空后台结果、workspace.poll()
   close_requested(...)    关闭前保存章节
```

状态变更直接改 `Wink` 的字段。按钮点击靠 `if button(ui, key, spec) { ... }` 的布尔
返回值表达。`ui.key(id, ...)` 只是 CPUI 的逐元素状态隔离（列表行的展开状态、动画进度），
不是应用层的事件总线。

界面上的每个字都是自己画的：`button.rs` 是一套自绘控件（五种状态 + 缓动动画），
`text.rs` 处理围绕编辑器的计算（字数、选区、摘要）。

## 数据放在哪

```
<数据目录>/
  wink.sqlite           全局库：作品、集合、供应商、模型、槽位、智能体、
                        工具权限、用量、设置、应用状态
  works/
    <id>.sqlite         每部作品一个库：章节树、大纲、人物、实体、关系、
                        伏笔、文档、会话、消息、规则、技能、记忆、版本、
                        故事状态、待办、灵感
  media/                图片等附件
  backups/
  logs/
```

**每部作品一个库**：单库损坏不影响其他作品，导出与备份也以作品为单位。作品之间的
数据互不可见——隔离靠的是「一库一作品」，不是每张表都带 `work_id` 过滤。

全局库只存作品本身的元数据（书名、作者、状态、标签、字数），不存正文。

详细说明见 [数据层](store.md)。

## 加新功能时

先想清楚它属于哪一层：

- 只是存取一种新数据 → 加到 `wink-core` 的结构体 + `wink-store` 的表与读写。
- 要让模型能操作它 → 加一个工具（`wink-agent/src/tools/`），并想清楚它的 `Effect`
  是只读、写入还是删除——这决定默认要不要问用户。
- 要在不同用途下用不同模型 → 加一个槽位（`wink-core` 的 `Slot`）。
- 要在系统提示里多一段 → 加到 `prompt::assemble` 的段落序列里，并加一个
  `PromptOptions` 开关，让快捷动作这类场景能关掉它。

跨越层的改动要顺着依赖链做：改了 `wink-core` 的字段，`wink-store` 的读写、
`wink-agent` 的工具、`wink-app` 的面板都要跟着看。
