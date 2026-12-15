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

wink 是一个桌面端的 AI 小说工作台：左边是章节树，右边是正文编辑器，旁边挂着 AI 面板。
AI 不只是聊天——它能直接读写你这部作品：查设定、写正文、记伏笔、维护人物状态。

**全部功能免费，没有会员，没有登录，没有积分。** 你自己填 API Key（BYOK），wink 只负责
把它用好。密钥存在本机，程序不联网收集任何数据。

## 功能

| 方面 | 能力 |
| --- | --- |
| 写作 | 章节树（卷 / 章 / 番外）、正文编辑器、章纲与细纲、张力值与情绪、字数与阅读时长统计 |
| 资料库 | 人物档案（动机、弧光、说话方式、知情边界）、设定实体（物品 / 势力 / 地点 / 技能 / 生物）、关系（带依据与证据）、伏笔账本、设定文档、大纲与时间线节拍 |
| AI 智能体 | 六个内置人格（主笔、正文写手、内容核验、编年史者、文风编辑、洞察分析师）、可自建人格与作品级硬约束规则 |
| AgentSkill | 写作方法沉淀成 `SKILL.md` 技能包，按需加载正文与附件；可从本地目录或 Git 仓库导入导出 |
| 工具调用 | 41 个带命名空间的工具，只读默认放行、写入与删除默认询问；审批可选「仅这一次 / 本会话 / 本作品 / 始终」 |
| 连续性 | 章节定稿后自动提取硬事实（编年史者），维护人物状态、关系与伏笔；事实冲突有明确的仲裁顺序 |
| 记忆 | 核心记忆注入每一次对话；后台整理合并重复、升级重要、移除过时 |
| 版本 | 每次保存与 AI 改动都留快照，可预览、可回滚；回滚本身也能再回滚 |
| 导出 | 导出纯文本或 Markdown，章节编号可选中文数字或阿拉伯数字，可含章纲、大纲与设定文档 |
| 待办 | 三列看板（待办 / 进行中 / 已关闭），与作品绑定 |
| 供应商 | OpenAI 兼容、Anthropic、Gemini、OpenAI Responses 四种协议；10 个常用服务商预设；按用途分槽位绑定不同模型 |
| 不丢稿 | 正文停手两秒自动保存；切章、关窗前各存一次；每次保存与 AI 改动都留快照 |
| 数据 | 全局库 + 每部作品一个独立 SQLite 库；软删除；直接复制数据目录即可备份 |

## 下载与构建

**Windows**：下载 `.msi` 双击安装。不需要管理员权限，装完有开始菜单与桌面快捷方式，
卸载走「设置 → 应用 → 已安装的应用」。程序是静态链接的，**不需要装任何运行库**。

不想装的话也可以用 `.zip`：解压后双击 `wink.exe` 即可。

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
每部作品一个 `works/<id>.sqlite`，还有 `media/` 与 `backups/`。

## 怎么用起来

1. 启动后走一遍引导：选你的 AI 服务商、填 API Key、挑一个主对话模型。
2. 在书架新建一部作品（或导入一本 TXT，wink 会按卷章切开）。
3. 在工作区写正文，右边的 AI 面板随时可以问「接着往下写」或者「第三章的钩子够不够」。

没有 API Key 也能用：编辑器、作品库、导出、版本历史都照常工作，只是 AI 那部分用不了。

## 架构

六个 crate，一条依赖链，每层只做一件事：

```
wink-core   领域模型与纯文本工具      无 IO、无界面
    ↑
wink-store  SQLite 存储              不联网
    ↑
wink-ai     BYOK 模型网关            四种协议的统一流式对话与工具调用
    ↑
wink-agent  智能体                  提示词组装、技能包按需加载、工具循环、权限审批
    ↑
wink-app    界面                    书架、工作区、设置，CPUI 即时模式绘制
    ↑
wink        可执行文件入口
```

分层的意思是加新功能时先想清楚它属于哪一层：`core` 不碰 IO，`store` 不联网，
`ai` 只管跟模型说话，`agent` 只管编排，`app` 只管画界面。

更细的设计说明在 [`docs/`](docs/)：

- [整体架构与数据流](docs/architecture.md)
- [数据层：库结构、软删除与迁移](docs/store.md)
- [模型网关：四种协议怎么统一](docs/ai.md)
- [智能体：工具循环、权限与提示组装](docs/agent.md)
- [界面：即时模式怎么画出来的](docs/app.md)
- [测试：测什么、怎么组织](docs/testing.md)

## 许可

GPL-3.0-or-later。详见 [LICENSE](LICENSE) 与 [NOTICE](NOTICE)。

界面由 [CPUI](https://cpui.io) 绘制（Apache-2.0）。
