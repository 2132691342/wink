//! 内置技能包：正文与附件，全部以文本形式内置在程序里。

use wink_core::ai::{ReferenceKind, Skill, SkillReference};
use wink_core::now_ms;
use wink_core::skill::SkillPack;
use wink_store::WorkDb;

use crate::Result;

/// 一个内置技能包。
#[derive(Debug, Clone, Copy)]
pub struct BuiltinSkill {
    /// 技能正文与 frontmatter（`SKILL.md`）。
    pub source: &'static str,
    /// 附件：（路径，内容）。
    pub references: &'static [(&'static str, &'static str)],
}

/// 内置技能包。
pub fn skills() -> &'static [BuiltinSkill] {
    &[
        BuiltinSkill {
            source: SETUP,
            references: &[],
        },
        BuiltinSkill {
            source: CHAPTER_WRITING,
            references: &[("density.md", DENSITY)],
        },
        BuiltinSkill {
            source: CHAPTER_PLANNING,
            references: &[("hooks.md", HOOKS)],
        },
        BuiltinSkill {
            source: GOLDEN_THREE,
            references: &[("checklist.md", GOLDEN_CHECKLIST)],
        },
        BuiltinSkill {
            source: CHARACTER_DESIGN,
            references: &[("archetypes.md", ARCHETYPES)],
        },
        BuiltinSkill {
            source: WORLD_BUILDING,
            references: &[("four-layers.md", FOUR_LAYERS)],
        },
        BuiltinSkill {
            source: CONTINUITY,
            references: &[("state-pack.md", STATE_PACK)],
        },
        BuiltinSkill {
            source: HUMANIZE,
            references: &[("traces.md", TRACES)],
        },
        BuiltinSkill {
            source: STYLE_IMITATION,
            references: &[],
        },
    ]
}

const SETUP: &str = r#"---
name: 创作向导
when_to_use: 适用于新书开篇、还没有确定核心设定时：与作者一起把一句话创意变成可写的大纲、人物和世界设定。
description: 渐进式开书问答：核心前提、主线目标、核心冲突、赌注、结局兑现、主角与世界观，再沉淀成作品规则。
metadata:
  category: 开书
---
# 创作向导

一次只问一个问题，等作者回答后再问下一个。不要一次抛出清单。

## 顺序

1. **一句话创意**：这本书讲什么？用一句话说。
2. **类型与读者**：写给谁看，在什么平台连载，篇幅预期。
3. **核心前提**：世界与主角的处境里，哪一条设定让故事只能这样发生？
4. **主线目标**：主角要什么？为了它愿意付出什么？
5. **核心冲突**：谁或什么挡着他？为什么不能绕开？
6. **赌注**：失败会失去什么？读者为什么在意？
7. **结局兑现**：最后要兑现什么承诺？先想结局，再想过程。
8. **主角**：姓名、身份、动机、弧光、说话方式、核心恐惧。
9. **对手**：与主角形成镜像的人，他的目标为什么同样正当？
10. **世界**：力量体系或规则的核心代价、三个关键地点、三个势力。

## 落库

每确认一项，就用工具写入：大纲（outline_set）、人物（character_upsert）、实体（entity_upsert）。
全部问完后，把作者反复强调的写法要求整理成作品规则（rule_create 之外用 memory_add 记为文风），
并用 beat_upsert 把主线拆成前五章的节拍。

## 注意

- 不替作者决定：给出两三个选项和各自的利弊，让作者选。
- 目标字数按类型给范围：短篇 3–10 万，中篇 20–50 万，长篇 100 万以上。
"#;

const CHAPTER_WRITING: &str = r#"---
name: 章节写作
when_to_use: 适用于小说：编写、续写或修改章节正文。
description: 章节正文写作阶段的规则：承接衔接、角色行为一致性、伏笔循环、段落密度与断章。
metadata:
  category: 结构
---
# 章节写作

## 写前

1. 读故事进度快照（story_state）：人物此刻在哪、知道什么、带着什么。
2. 读上一章的结尾和本章的章纲（chapter_get）。
3. 读本章出场人物的档案（character_get），尤其是说话方式与信息边界。
4. 查伏笔账本（foreshadow_list）：本章该埋什么、该兑现什么。

## 写中

- 遵守「正文质量基线」与「写作手艺」。
- 叙事段落 40–120 字；连续三段短于 40 字要合并。
- 每 300 字一个爽点，每 500 字一个钩子。
- 断章用 80/20 法则：最后两成进入新的紧迫，在句号前停。

## 写后

1. 用 chapter_update 写入正文。
2. 更新本章的张力值与情绪。
3. 列出本章新埋的伏笔，用 foreshadow_upsert 登记。
4. 定稿后请编年史者提取事实，更新故事进度。

密度与钩子的具体数字见附件 density.md。
"#;

const DENSITY: &str = r#"# 密度与钩子

| 项目 | 标准 |
| --- | --- |
| 爽点 | 每 300 字 1 个 |
| 钩子 | 每 500 字 1 个 |
| 完整悬念 | 每 1000–1500 字 1 个 |
| 目标字数 | 章节目标 ±10% |
| 叙事段落 | 40–120 字（约 3–5 行手机屏） |
| 连续短段 | 连续 3 段短于 40 字视为违规 |
| 断章 | 80/20：最后两成进入新的紧迫 |
| 高潮前铺垫 | 3–5 章 |
| 高潮后喘息 | 1–2 章 |

## 钩子轮换

不要连续两次用同一种钩子，按这个顺序轮换：

悬念（发生了什么）→ 危机（来不及了）→ 反转（原来如此）→ 秘密（有人在隐瞒）→ 代价（这次要付出什么）

## 惊喜词频率

仿佛、忽然、竟、竟然、猛地、猛然、不禁、宛如：每 3000 字不超过 1 次。
"#;

const CHAPTER_PLANNING: &str = r#"---
name: 章节规划
when_to_use: 适用于小说：规划接下来几章的走向、安排小周期、分配伏笔的埋与兑。
description: 3–5 章的小周期规划：每章的目标、钩子、伏笔的埋与兑、支线控制。
metadata:
  category: 结构
---
# 章节规划

## 小周期

以 3–5 章为一个小周期：每个周期有一个明确的小高潮和一次兑现。

- 每章开的新钩子数不少于回收的钩子数。
- 一章里新开的钩子不超过 2 个，最好与刚回收的钩子有因果关系。
- 活跃支线不超过 1 条（主线之外）。

## 每章要定的事

1. 目标：这一章主角要达成什么。
2. 障碍：谁挡着，代价是什么。
3. 结果：达成了、部分达成，还是失败。
4. 钩子：章末留给读者的未答之问。
5. 伏笔：埋哪条、兑现哪条。
6. 张力：预期 0–10。

## 落库

用 beat_upsert 把周期拆成节拍；用 chapter_update 写每章的章纲（outline）。
钩子的写法见附件 hooks.md。
"#;

const HOOKS: &str = r#"# 钩子写法

## 六种钩子

1. **悬念**：抛出反常的事实，不解释。「门是从里面锁上的。」
2. **危机**：给出时限与代价。「天亮之前找不到他，他就死了。」
3. **反转**：推翻读者刚建立的判断。「那个人不是来杀他的。」
4. **秘密**：有人明显在隐瞒。「她把信塞回袖子里。」
5. **代价**：赢了，但付出了什么。「他拿到了钥匙，也暴露了自己。」
6. **选择**：两难摆在面前。「救她，还是追他。」

## 用法

- 章末钩子必须由本章的情节自然引出，不靠突然出现的新人物或新设定。
- 钩子在下一章必须得到回应：兑现或明确推迟（推迟不超过三章）。
- 不连续两章用同一种钩子。
"#;

const GOLDEN_THREE: &str = r#"---
name: 黄金三章
when_to_use: 适用于新书开篇、修改前三章，或诊断开篇留存问题时。
description: 前三章的硬指标：主角可见动作、钩子、核心冲突的出场位置，以及五种类型的变体和反模式。
metadata:
  category: 开书
---
# 黄金三章

## 硬指标

- 主角的**可见动作**出现在前 200 字。
- 第一个**钩子**出现在前 300 字。
- **核心冲突**在前 800 字露头。
- 第一章结尾必须有一个让人想翻第二章的钩子。
- 第三章之前，让读者知道：主角要什么、谁挡着他、失败的代价。

## 五条红线

1. 不从天气、环境或世界背景开头。
2. 不在第一章里解释力量体系或历史。
3. 不让主角被动挨打超过半章。
4. 不引入超过三个有名有姓的人物。
5. 不用「他不知道的是」这类全知旁白制造悬念。

## 类型变体

- **玄幻仙侠**：开篇即冲突（退婚、追杀、测试），主角当场被逼到墙角。
- **都市现实**：从一个具体的麻烦开始（欠债、被辞退、家人出事），当天就要解决。
- **悬疑诡异**：第一段出现不正常的事，第二段主角已经无法回头。
- **系统流**：系统出现即带来第一个任务和第一个惩罚。
- **无限流**：第一场试炼有明确的规则和明确的死亡。

逐条检查清单见附件 checklist.md。
"#;

const GOLDEN_CHECKLIST: &str = r#"# 黄金三章检查清单

## 第一章

- [ ] 前 200 字：主角做了什么可见的动作？
- [ ] 前 300 字：钩子是什么？
- [ ] 前 800 字：核心冲突露头了吗？
- [ ] 章末钩子：读者会想翻第二章吗？
- [ ] 出场人物不超过三个。

## 第二章

- [ ] 回应了第一章的钩子。
- [ ] 主角主动做了一次选择（不是被推着走）。
- [ ] 让读者知道失败的代价。

## 第三章

- [ ] 主线目标明确。
- [ ] 主要对手或障碍露面。
- [ ] 世界规则通过情节展示了一次（不是讲解）。
- [ ] 第三章结尾的钩子比第一章的更大。

## 反模式

- 开篇三段都在描写环境。
- 第一章有五六个名字，读者记不住。
- 主角被救了才活下来，自己没做成任何事。
- 用旁白告诉读者「这是一个弱肉强食的世界」。
"#;

const CHARACTER_DESIGN: &str = r#"---
name: 人设设计
when_to_use: 适用于小说：设计新人物、深化已有的人物档案、诊断人物扁平或行为失真时。
description: 主角与配角的功能位、性格内核、动机与弧光、对话区分、群像管理。
metadata:
  category: 人物
---
# 人设设计

## 人物档案的八项

1. 定位：主角 / 重要配角 / 配角 / 对手 / 路人。
2. 身份与年龄：社会位置、在这个故事里最在乎什么。
3. 动机：想要什么，为什么想要。
4. 弧光：从哪里出发，到哪里结束，中间被什么改变。
5. 外在表现：外貌、说话方式、习惯动作、可观察的气质。
6. 性格内核：三条行为标签，每条写明触发情境。
7. 故事状态：当前位置、伤势、持有物、能力、情绪、目标、知情边界。
8. 秘密：他最不想让人知道的事。

## 功能位

每个配角至少承担一项功能：推动情节、揭示设定、给主角施压、替读者提问、情感锚点。
不承担功能的角色应当合并或删除。

## 对话区分

给每个人物固定的说话特征：句长、口头禅、是否用敬语、回避的方式。
遮住名字读对话，应当能分清是谁。

## 群像

同场人物超过四个时，用一个明确的视角人物过滤：只写他注意到的、叫得出名字的。

常见原型见附件 archetypes.md。
"#;

const ARCHETYPES: &str = r#"# 常见人物原型

| 原型 | 核心 | 弧光方向 |
| --- | --- | --- |
| 孤儿 | 没有归属，渴望被需要 | 找到归属，或接受孤独 |
| 复仇者 | 被夺走了重要的人或物 | 放下仇恨，或被仇恨吞没 |
| 守护者 | 把保护某人当作全部意义 | 学会放手，或为保护而牺牲 |
| 骗子 | 用谎言保护自己 | 说出真话，或骗到自己也信了 |
| 理想主义者 | 相信世界可以变好 | 面对现实后仍不放弃，或彻底幻灭 |
| 实用主义者 | 只看结果 | 在关键时刻选择原则，或放弃原则 |
| 背叛者 | 曾经站在主角一边 | 回归，或一去不返 |
| 镜像对手 | 与主角目标相反、信念相同 | 证明谁的道路更对 |

## 对手设计

对手的目标必须同样正当：读者能理解他为什么这么做，甚至希望他成功。
对手的失败应当来自他自己的局限，而不是主角的运气。
"#;

const WORLD_BUILDING: &str = r#"---
name: 世界观设定
when_to_use: 适用于小说：搭建或深化世界观、核对设定自洽、安排设定信息的释放节奏时。
description: 力量体系、地图层级、势力格局、资源经济、设定揭示节奏、体系自洽与信息释放。
metadata:
  category: 世界
---
# 世界观设定

## 五个部分

1. **力量体系**：层级、获得方式、代价、限制、克制关系。代价必须和收益同量级。
2. **地图层级**：大陆 → 国 → 城 → 街巷；每层的距离与通行时间要一致。
3. **势力格局**：每个势力的目标、资源、与其他势力的利益关系。冲突来自利益，不来自标签。
4. **资源经济**：钱、灵石、粮食、情报怎么流通，谁掌握稀缺资源。
5. **历史与神话**：只写会影响当下选择的部分。

## 四层揭示

设定按四层释放，见附件 four-layers.md。

## 自洽检查

- 能力边界：有没有「这么强为什么早不用」的问题。
- 地图距离：来回时间是否与剧情节奏冲突。
- 信息边界：谁知道什么，消息怎么传开。
- 体系代价：越级使用能力是否付出了相应代价。

用 entity_upsert 把设定写进实体（物品、势力、技能、地点），用 document_upsert 写长篇设定文档。
"#;

const FOUR_LAYERS: &str = r#"# 四层揭示法

| 层 | 读者看到什么 | 何时揭示 | 手法 |
| --- | --- | --- | --- |
| 表层 | 世界看起来是什么样 | 开篇 1–10 章 | 人物日常、具体物件 |
| 隐藏 | 表面之下的规则 | 第一个小高潮前后 | 反常现象、人物对话里的暗示 |
| 本质 | 规则为什么是这样 | 中段大高潮 | 关键事件揭穿旧认知 |
| 元设定 | 世界之外的真相 | 结局前 | 重构读者对前文的理解 |

## 原则

- 每层只揭示一部分，留一部分给下一层。
- 揭示通过事件，不通过讲解：让读者从「原来如此」里自己拼出来。
- 上一层被推翻时，前文要有伏笔支撑（用 foreshadow_upsert 登记）。
"#;

const CONTINUITY: &str = r#"---
name: 长篇连续性
when_to_use: 适用于小说：写作前取状态包、写后提取事实、排查前后矛盾时。
description: 写前状态包、上下文优先级、人物信息边界、伏笔账本、写后事实提取。
metadata:
  category: 连续性
---
# 长篇连续性

## 写前状态包

写一章之前，按这个顺序取材料：

1. 故事进度快照（story_state）最近三份。
2. 上一章正文（chapter_get，只读结尾 500 字）。
3. 本章章纲（chapter_get，without_content）。
4. 出场人物的档案（character_get），重点看故事状态与知情边界。
5. 活跃伏笔（foreshadow_list，状态为已埋）。

## 上下文优先级

材料冲突时按事实仲裁顺序采信：正文 → 写后事实提取 → 人物档案 → 设定文档 → 伏笔 → 大纲。
不要为了「圆回来」擅自改已经发表的正文。

## 写后事实提取

章节定稿后，提取这些硬事实并写进快照：

- 人物：位置、伤势、持有物、能力、情绪、目标、知情边界的变化。
- 关系：新建、终止、性质变化，带依据和证据位置。
- 伏笔：新埋的、推进的、兑现的。
- 设定：首次出现的能力、物品、地点及其规则。
- 时间线：事件发生的相对时间。

状态包的字段见附件 state-pack.md。
"#;

const STATE_PACK: &str = r#"# 故事状态快照的字段

```json
{
  "chapter_id": 12,
  "summary": "林渊在临渊城外被赵家的人截住，断剑被夺，负伤逃入乱葬岗。",
  "payload": {
    "character_states": [
      { "name": "林渊", "location": "乱葬岗", "injuries": "左肩刀伤", "possessions": "无（断剑被夺）", "emotion": "愤怒", "goal": "夺回断剑", "knowledge": "知道赵家与城主府有勾结" }
    ],
    "relation_changes": [
      { "source": "林渊", "target": "赵无极", "relation": "敌对", "proof": "赵家派人截杀", "evidence": "第十二章第二段" }
    ],
    "active_foreshadowings": ["玉佩", "老仆的真实身份"],
    "new_facts": ["断剑可以斩开结界", "乱葬岗夜间有异响"],
    "timeline": ["第 3 年冬 · 临渊城外"]
  }
}
```

## 规则

- 只写正文里明确出现的事实，不推测。
- `summary` 一句话说清这一章改变了什么。
- 每一项都要能在正文里找到出处。
"#;

const HUMANIZE: &str = r#"---
name: 去 AI 味
when_to_use: 适用于小说：润色文字、去掉 AI 腔、改写生硬的段落时。
description: AI 废话与宣传腔的识别和改写、连接词堆砌、破折号、三段式法则、被动转主动。
metadata:
  category: 文风
---
# 去 AI 味

## 常见痕迹

1. **破折号**：——、—。一律删掉，改成逗号、句号或直接断开。
2. **连接词堆砌**：与此同时、不仅……而且、因此、所以、于是、然而。
3. **惊喜词**：仿佛、宛如、忽然、猛地、猛然、竟然、居然、不禁。每 3000 字不超过 1 次。
4. **套话与宣传腔**：值得一提的是、不得不说、让人不禁、令人、显而易见、众所周知。
5. **三段式排比**：三个结构相同的短句连用。
6. **无信息量的形容词**：冰冷的、温暖的、不易察觉的、意味深长的。
7. **总结式结尾**：段落末尾用一句话概括这一段的意思。

## 改法

- 被动转主动：「被……所……」改成「……把……」。
- 删副词：真的、非常、十分、极其。
- 长句拆开：超过 40 字的句子在动作切换处断开。
- 用具体代替抽象：不写「他很愤怒」，写他做了什么。
- 保持事实、人物行为、情节走向不变。

逐条对照表见附件 traces.md。
"#;

const TRACES: &str = r#"# AI 痕迹对照表

| 痕迹 | 原句 | 改后 |
| --- | --- | --- |
| 破折号 | 他走了——真的走了。 | 他走了。真的走了。 |
| 连接词堆砌 | 与此同时，他忽然笑了。 | 他笑了一声。 |
| 惊喜词 | 他仿佛看见了什么。 | 他停下脚步。 |
| 套话 | 值得一提的是，他的眼神中闪过一丝落寞。 | 他低下头。 |
| 三段式 | 他很冷，他很累，他很怕。 | 他冷得发抖，累得想坐下，可不敢停。 |
| 无信息量形容词 | 一道冰冷的目光。 | 他看了他一眼，没有说话。 |
| 总结式结尾 | 这一刻，他终于明白了力量的真谛。 | 他握紧了剑。 |
| 被动 | 城门被守卫所关闭。 | 守卫关了城门。 |
| 副词堆砌 | 他真的非常生气。 | 他把杯子摔在地上。 |
"#;

const STYLE_IMITATION: &str = r#"---
name: 文风仿写
when_to_use: 适用于小说：提取一段范文的文风特征，或按已有的文风画像进行仿写时。
description: 从样文中提取可量化的文风画像（句长、段落、对话占比、意象、节奏），并按画像仿写。
metadata:
  category: 文风
---
# 文风仿写

## 提取画像

读一段范文（至少 2000 字），输出：

1. 句长分布：平均句长、最长句、最短句；短句（少于 10 字）的占比。
2. 段落：平均段长、是否空行、段首是否缩进。
3. 对话占比：对话行数 / 总行数。
4. 人称与视角：第一人称 / 第三人称限知 / 全知；视角是否切换。
5. 意象与词汇：反复出现的意象、口头禅、偏好的动词。
6. 节奏：动作段与描写段的比例；段落之间如何转场。
7. 标点习惯：是否用破折号、省略号、引号样式。

## 仿写

按画像写，不照搬范文的句子、人物、情节或世界观。

## 泄漏检查

仿写完成后逐句对照范文，确认没有连续 8 个字以上与范文相同。

## 落库

把画像用 memory_add 存为文风记忆（kind = style），或写成一份设定文档。
"#;

/// 把一个内置技能包解析成可安装的技能。
/// # Errors
/// 内置的 `SKILL.md` 无法解析。
pub fn skill_from(def: &BuiltinSkill) -> Result<Skill> {
    let pack: SkillPack = wink_core::skill::parse(def.source).map_err(crate::Error::Core)?;
    let now = now_ms();
    let references: Vec<SkillReference> = def
        .references
        .iter()
        .map(|(path, content)| SkillReference {
            id: 0,
            skill_id: 0,
            reference_path: (*path).to_owned(),
            reference_kind: ReferenceKind::from_extension(path).unwrap_or(ReferenceKind::Markdown),
            reference_content: (*content).to_owned(),
            reference_size: content.len() as i64,
        })
        .collect();
    Ok(Skill {
        id: 0,
        call_name: wink_core::skill::call_name(&pack.skill_meta.skill_name, pack.skill_meta.call_name.as_deref()),
        skill_name: pack.skill_meta.skill_name,
        when_to_use: pack.skill_meta.when_to_use,
        skill_description: pack.skill_meta.skill_description,
        skill_category: pack.skill_meta.skill_category,
        skill_body: pack.skill_body,
        skill_references: references,
        is_enabled: true,
        is_builtin: true,
        skill_version: pack.skill_meta.skill_version.unwrap_or(1),
        is_revoked: false,
        skill_source: "builtin".to_owned(),
        created_at: now,
        created_by: String::new(),
        updated_at: now,
        updated_by: String::new(),
        deleted_at: None,
        remark: String::new(),
    })
}

/// 把内置技能安装到作品库：已存在同名内置技能时不覆盖（保留用户的编辑）。
/// # Errors
/// 内置技能无法解析，或写入作品库失败。
pub fn install_skills(db: &WorkDb) -> Result<usize> {
    let existing = db.skills()?;
    let mut created = 0;
    for def in skills() {
        let skill = skill_from(def)?;
        if existing.iter().any(|installed| installed.call_name == skill.call_name) {
            continue;
        }
        db.install_skill(&skill, false)?;
        created += 1;
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wink_store::{Paths, Store};

    #[test]
    fn every_builtin_skill_parses_and_has_a_valid_call_name() {
        let skills = skills();
        assert!(skills.len() >= 8);
        let mut call_names = Vec::new();
        for def in skills {
            let skill = skill_from(def).unwrap();
            assert!(
                wink_core::skill::is_valid_call_name(&skill.call_name),
                "{}",
                skill.call_name
            );
            assert!(!skill.when_to_use.is_empty(), "{}", skill.skill_name);
            assert!(!skill.skill_description.is_empty(), "{}", skill.skill_name);
            assert!(!skill.skill_category.is_empty(), "{}", skill.skill_name);
            assert!(skill.skill_body.contains("# "), "{}", skill.skill_name);
            assert!(skill.is_builtin);
            assert_eq!(skill.skill_references.len(), def.references.len());
            for (reference, (path, content)) in skill.skill_references.iter().zip(def.references) {
                assert_eq!(reference.reference_path, *path);
                assert_eq!(reference.reference_content, *content);
                assert_eq!(reference.reference_kind, ReferenceKind::Markdown);
                assert_eq!(reference.reference_size, content.len() as i64);
            }
            call_names.push(skill.call_name);
        }
        call_names.sort();
        let unique = call_names.len();
        call_names.dedup();
        assert_eq!(call_names.len(), unique);
    }

    #[test]
    fn skill_call_names_are_ascii_tools_names() {
        let call_names: Vec<String> = skills().iter().map(|def| skill_from(def).unwrap().call_name).collect();
        for call_name in &call_names {
            assert!(
                call_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "{call_name}"
            );
        }
    }

    #[test]
    fn install_skills_fills_the_work_database_and_keeps_user_edits() {
        let root = std::env::temp_dir().join(format!("wink-builtin-skills-{}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        assert_eq!(install_skills(&db).unwrap(), skills().len());
        assert_eq!(install_skills(&db).unwrap(), 0);

        // 中文技能名的调用名由内容哈希生成，按显示名找到「去 AI 味」再改它。
        let mut edited = db
            .skills()
            .unwrap()
            .into_iter()
            .find(|skill| skill.skill_name == "去 AI 味")
            .unwrap();
        edited.skill_body = "用户改过的正文".to_owned();
        db.install_skill(&edited, true).unwrap();
        assert_eq!(install_skills(&db).unwrap(), 0);
        let after = db
            .skills()
            .unwrap()
            .into_iter()
            .find(|skill| skill.skill_name == "去 AI 味")
            .unwrap();
        assert_eq!(after.skill_body, "用户改过的正文");

        let references = db.references(edited.id).unwrap();
        assert_eq!(references.len(), 1);
        assert_eq!(references[0].reference_path, "traces.md");
        drop(db);
        drop(store);
        let _ = std::fs::remove_dir_all(&root);
    }
}
