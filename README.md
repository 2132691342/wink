<h1 align="center">wink</h1>

<p align="center">
  开源免费的 AI 小说工作台。没有会员，没有登录，密钥只存在你自己的电脑上。
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue" alt="License"></a>
  <img src="https://img.shields.io/badge/Rust-2024-b7410e" alt="Rust">
  <img src="https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-555" alt="Platforms">
  <img src="https://img.shields.io/badge/UI-CPUI-6e40c9" alt="CPUI">
</p>

---

## wink 是什么

wink 是一个本地优先的桌面 AI 小说工作台：左边是章节树，中间是正文编辑器，
右边是能直接读写作品的 AI 面板，设置里管理供应商、模型、技能、权限与用量。

**全部功能免费，没有会员，没有登录，没有积分，没有云端中转。** 用户自己填写
API Key（BYOK），密钥保存在本机 SQLite 里；所有 AI 请求直接发往用户配置的供应商地址。

## 功能

| 方面 | 能力 |
| --- | --- |
| 写作 | 章节树（卷 / 章 / 番外）、正文编辑器、章纲与细纲、张力与情绪、字数与阅读时长统计、中文自动排版 |
| 资料库 | 人物档案（动机、弧光、说话方式、知情边界、故事状态）、设定实体（物品 / 势力 / 生物 / 技能 / 地点）、带依据与证据的关系、伏笔账本、设定文档树、全书大纲与时间线节拍 |
| AI 智能体 | 6 个内置人格（主笔、正文写手、内容核验、编年史者、文风编辑、洞察分析师）；支持作品级覆盖与禁用；作品级硬约束规则 |
| AgentSkill | `SKILL.md` 技能包，按需加载正文与 `references/` 附件；内置 9 个技能；支持从本地目录或 Git 仓库导入，模块可导出为目录 |
| 工具调用 | 41 个带命名空间的工具；只读默认放行，写入与删除默认询问；审批可选仅这一次 / 本会话 / 本作品 / 始终允许 |
| 连续性 | 章节定稿后由编年史者提取硬事实，写入故事进度快照并维护人物状态、关系与伏笔；冲突按固定仲裁顺序处理 |
| 记忆 | 核心记忆注入每次对话；支持从会话提取记忆、后台整理合并重复与移除过时 |
| 版本 | 每次手动保存、AI 改稿、回滚都留快照；可预览、可回滚，回滚本身也能再回滚 |
| 快捷动作 | 选中文字后扩写 / 润色 / 续写 / 消痕；消痕包含本地痕迹扫描、定点改写与验收扫描 |
| 自动化工作流 | 把人物素材、设定元素、细节素材、写作规范、限制条件、章纲规划、正文写作、内容审核串成节点流水线，一次启动连续产出多章或整本书；支持进度显示、停止、自动修订与运行记录 |
| 导出 | 纯文本或 Markdown；章节编号可选中文、阿拉伯数字或不编号；可导出正文、章纲、设定文档与全书大纲 |
| 待办 | 三列看板（待办 / 进行中 / 已完成），与作品绑定，支持从待办推进状态 |
| 供应商 | OpenAI 兼容、Anthropic、Gemini、OpenAI Responses 四种协议；10 个常用预设；保存各用途的模型槽位（运行时读取主对话与记忆整理槽位） |
| 不丢稿 | 正文停手 2 秒自动保存；切章、回书架、关窗前各保存一次；保存失败有提示 |
| 数据 | 全局库 + 每部作品一个独立 SQLite 库；大部分对象软删除；复制数据目录即可备份 |
| 界面 | 靛蓝主题（浅色 / 深色 / 跟随系统）；自绘按钮五种状态；卡片、统计块、导航行、空状态、渐变封面、全屏引导 |

## 设计取向

- **本地优先、BYOK**：作品、密钥、用量全部落在本机 SQLite，AI 请求直连用户配置的模型服务。
  优势是数据可控、没有账号与订阅；代价是没有多设备同步，密钥与备份由用户自己保管。
- **一作品一库**：全局库存书架与配置，每部作品一个独立 SQLite。单库损坏不影响其他作品，
  备份、删除与导出都以作品为单位；代价是跨作品统计需要逐个打开作品库。
- **界面与耗时任务分离**：界面线程只绘制与派发任务，模型调用、导入导出、工作流都在后台线程，
  结果通过通道回到界面。优势是长任务期间窗口不假死；代价是后台任务各自打开数据库连接，
  并通过任务标识管理取消。
- **即时模式自绘界面**：没有保留的控件树，界面状态就是 `Wink` 与 `Workspace` 的字段；
  全部按钮走同一套五态自绘组件（默认、悬停放大、按下缩小、禁用、加载）。优势是状态同步代码少、
  视觉统一；代价是每帧重画，布局与动效需要自己维护并用离屏截图验证。
- **直接生成的工作流**：自动化工作流把素材节点拼成上下文，按「章纲 → 逐章写作 → 审核修订」
  直接调用模型并写入作品库，不经过工具循环。优势是链路可控、每步产物可检查；代价是串行执行，
  耗时与 token 随章节数增长，一次运行最多 30 章。

## 下载与构建

**Windows**：下载 `.msi` 双击安装。每用户安装到 `%LOCALAPPDATA%\Programs\wink`，
不需要管理员权限，装完有开始菜单与桌面快捷方式，卸载走「设置 → 应用 → 已安装的应用」。
可执行文件静态链接 C 运行库，**不需要额外安装 Visual C++ 运行库**。

不想安装也可以用 `.zip`：解压后双击 `wink.exe` 即可。

**macOS 与 Linux**：下载 `.tar.gz` 解压后运行 `wink`。

在 [Releases](https://github.com/2132691342/wink/releases) 页面取对应平台的包：

| 平台 | 取哪个包 |
| --- | --- |
| Windows | `wink-<版本>-x86_64-pc-windows-msvc.msi`（或同名 `.zip`） |
| macOS（Apple 芯片） | `wink-<版本>-aarch64-apple-darwin.tar.gz` |
| macOS（Intel） | `wink-<版本>-x86_64-apple-darwin.tar.gz` |
| Linux | `wink-<版本>-x86_64-unknown-linux-gnu.tar.gz` |

从源码构建：

```bash
git clone https://github.com/2132691342/wink.git
cd wink
cargo build --release
```

产物在 `target/release/wink`。Windows 上需要
[Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) 与 Rust 工具链。

工具链版本见 `rust-toolchain.toml`（固定到 1.99.1）；代码本身要求 Rust 1.89 或更高
（见 `Cargo.toml` 的 `rust-version`）。

```bash
cargo test --workspace          # 跑测试
cargo clippy --workspace --all-targets
cargo fmt --all
```

## 数据放在哪

| 平台 | 路径 |
| --- | --- |
| Windows | `%APPDATA%\wink` |
| macOS | `~/Library/Application Support/wink` |
| Linux | `~/.local/share/wink` |

环境变量 `WINK_HOME` 可以改到别处。**备份就是复制这个目录**——全局库 `wink.sqlite`、
每部作品一个 `works/<id>.sqlite`，还有 `media/`、`backups/` 与 `logs/`。

## 怎么用起来

1. 启动后走一遍全屏引导：选 AI 服务商预设、填 API Key、拉取并绑定一个主对话模型。
2. 在书架新建一部作品，或导入一本 TXT（按「第 N 卷 / 第 N 章」切开）。
3. 在工作区写正文；右侧 AI 面板可以让它查设定、列提纲、续写正文、检查伏笔。
4. 想批量产出章节时打开「工作流」：配好素材、章纲、写作、审核节点，点「运行」即可连续写出多章。
5. 在设置里管理供应商、模型与用途槽位、技能包、工具权限和用量。

没有 API Key 也能用：编辑器、书架、资料库、导出、版本历史与待办都照常工作，AI 相关按钮会禁用并给出提示。

## 架构

六个 crate，一条单向依赖链，每层只做一件事：

```
wink-core   领域模型、协议报文、中文文本工具、SKILL.md 解析   无 IO、无界面
    ↑
wink-store  SQLite 持久化                                    不联网
    ↑
wink-ai     BYOK 模型网关                                    四种协议的统一流式对话与工具调用
    ↑
wink-agent  智能体                                          提示词组装、工具循环、权限、技能、记忆
    ↑
wink-app    界面                                            书架、工作区、设置、后台任务调度
    ↑
wink        可执行文件入口
```

分层原则：`core` 不碰文件、网络与界面；`store` 不联网、不解析提示词；
`ai` 不知道工具的业务含义；`agent` 不碰界面，通过回调送出进度；
`app` 只消费下层接口，所有耗时操作转成后台任务。

更细的设计说明在 [`docs/`](docs/)：

- [整体架构与数据流](docs/architecture.md)
- [数据层：库结构、软删除与迁移](docs/store.md)
- [模型网关：四种协议怎么统一](docs/ai.md)
- [智能体：工具循环、权限与提示组装](docs/agent.md)
- [界面：即时模式、组件与交互](docs/app.md)
- [测试：原则、场景与装置](docs/testing.md)

## 许可

GPL-3.0-or-later。详见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。

界面由 [CPUI](https://cpui.io) 绘制（Apache-2.0）。
