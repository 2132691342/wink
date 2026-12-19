//! 选中文字后的快捷动作与消痕（去 AI 味）：扩写、润色、续写各做一次模型调用。
//! 消痕先在本地扫描「AI 痕迹」，把命中的句子连同上下文交给模型定点改写，再做一次验收扫描。
//! 这些动作不改作品库：结果以文本返回，由界面或调用方决定是否采纳。

use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};
use wink_core::chat::{ChatMessage, ChatModel, ChatRequest, StreamEvent};

use crate::builtin;
use crate::{Error, Result};

/// 快捷动作的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// 扩写：把简略的叙述展开成有画面、有动作的段落。
    Expand,
    /// 润色：改文字，不改事实。
    Polish,
    /// 续写：接着往下写。
    Continue,
    /// 消痕：去掉 AI 味。
    Humanize,
}

impl ActionKind {
    /// 全部动作。
    pub const ALL: [ActionKind; 4] = [
        ActionKind::Expand,
        ActionKind::Polish,
        ActionKind::Continue,
        ActionKind::Humanize,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            ActionKind::Expand => "扩写",
            ActionKind::Polish => "润色",
            ActionKind::Continue => "续写",
            ActionKind::Humanize => "消痕",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<ActionKind> {
        ActionKind::ALL.into_iter().find(|kind| kind.label() == text)
    }
}

/// 一次快捷动作的输入。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionInput {
    /// 选中的文字；续写时为空。
    pub selected_text: String,
    /// 选中文字之前的内容。
    pub context_before: String,
    /// 选中文字之后的内容。
    pub context_after: String,
    /// 动作的附加要求（可选）。
    pub action_instruction: String,
    /// 作品规则（硬约束），随请求注入。
    pub work_rules: String,
}

/// 一个动作的系统提示。
pub fn system_prompt(kind: ActionKind, input: &ActionInput) -> String {
    let mut prompt = builtin::fragments().join("\n\n");
    prompt.push_str("\n\n");
    prompt.push_str(match kind {
        ActionKind::Expand => {
            "你的任务是把作者选中的文字扩写：补出画面、动作、感官细节和人物反应，让简略的叙述变成可以读的段落。\
             不新增剧情转折，不改变已经写明的事实，不替作者做决定。扩写后的篇幅约为原文的两到三倍。\
             只输出扩写后的文字，不要解释，不要加引号。"
        }
        ActionKind::Polish => {
            "你的任务是为作者选中的文字润色：改掉生硬、重复、拖沓的句子，让节奏更顺、语言更准。\
             不改变任何事实、人物行为和情节走向，不增删信息。只输出润色后的文字，不要解释。"
        }
        ActionKind::Continue => {
            "你的任务是为作者续写：紧接已有的内容往下写，保持同一个人称和语气，承接上文留下的钩子。\
             不重复上文已经写过的内容，不擅自收束剧情。写一到两个自然段。只输出续写的文字，不要解释。"
        }
        ActionKind::Humanize => {
            "你的任务是为作者选中的文字消痕（去掉 AI 味）：改掉套话、连接词堆砌、破折号、三段式排比和\
             没有信息量的形容词，让句子像人写的。\
             不改变任何事实、人物行为和情节走向，不增删信息；把被动句改成主动句，删掉多余的副词。\
             只输出改写后的文字，不要解释。"
        }
    });
    if !input.work_rules.trim().is_empty() {
        prompt.push_str("\n\n# 作品规则（硬约束）\n\n");
        prompt.push_str(input.work_rules.trim());
    }
    prompt.push_str(
        "\n\n# 本次调用方式（最高优先级）\n\n\
         本次是直接改写调用：没有提供任何工具，不能调用工具、加载技能或读取作品库；\
         不要输出任何工具调用标记、思考过程或解释，只输出改写后的文字。",
    );
    prompt
}

/// 一个动作的用户消息：选中的文字和它的上下文。
pub fn user_message(kind: ActionKind, input: &ActionInput) -> String {
    let mut out = String::new();
    if !input.context_before.trim().is_empty() {
        out.push_str("【上文】\n");
        out.push_str(&tail(input.context_before.trim(), 1200));
        out.push_str("\n\n");
    }
    if kind != ActionKind::Continue {
        out.push_str("【选中】\n");
        out.push_str(input.selected_text.trim());
        out.push_str("\n\n");
    }
    if !input.context_after.trim().is_empty() {
        out.push_str("【下文】\n");
        out.push_str(&head(input.context_after.trim(), 800));
        out.push_str("\n\n");
    }
    if !input.action_instruction.trim().is_empty() {
        out.push_str("【要求】\n");
        out.push_str(input.action_instruction.trim());
        out.push_str("\n\n");
    }
    out.push_str(match kind {
        ActionKind::Expand => "请输出扩写后的文字。",
        ActionKind::Polish => "请输出润色后的文字。",
        ActionKind::Continue => "请输出续写的文字。",
        ActionKind::Humanize => "请输出去掉 AI 味之后的文字。",
    });
    out
}

/// 执行一次快捷动作。`events` 收到正文增量。
/// # Errors
/// 模型调用失败。
pub fn run(
    kind: ActionKind,
    input: &ActionInput,
    model: &dyn ChatModel,
    model_name: &str,
    temperature: Option<f32>,
    cancel: &AtomicBool,
    events: &mut dyn FnMut(StreamEvent),
) -> Result<String> {
    if kind != ActionKind::Continue && input.selected_text.trim().is_empty() {
        return Err(Error::Format("没有选中任何文字".to_owned()));
    }
    let request = ChatRequest::new(model_name, vec![ChatMessage::user(user_message(kind, input))])
        .system_prompt(system_prompt(kind, input));
    let mut request = request;
    request.sampling_temperature = temperature;
    // 有的供应商只把文字放在流里，最后的消息正文是空的：以流里收到的为准。
    let mut streamed = String::new();
    let result = model.stream(&request, cancel, &mut |event| {
        if let StreamEvent::Text(chunk) = &event {
            streamed.push_str(chunk);
        }
        events(event);
    })?;
    let text = if result.reply_message.message_content.trim().is_empty() {
        streamed
    } else {
        result.reply_message.message_content
    };
    Ok(text.trim().to_owned())
}

// ---- 消痕 ----

/// 消痕的强度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    /// 极轻：只改最刺眼的地方。
    Minimal,
    /// 轻。
    Light,
    /// 适中。
    #[default]
    Medium,
    /// 强。
    Strong,
    /// 极强：可以重写句子。
    Aggressive,
}

impl Strength {
    /// 全部强度。
    pub const ALL: [Strength; 5] = [
        Strength::Minimal,
        Strength::Light,
        Strength::Medium,
        Strength::Strong,
        Strength::Aggressive,
    ];

    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            Strength::Minimal => "极轻",
            Strength::Light => "轻",
            Strength::Medium => "适中",
            Strength::Strong => "强",
            Strength::Aggressive => "极强",
        }
    }

    /// 按存储的名字取值。
    pub fn from_label(text: &str) -> Option<Strength> {
        Strength::ALL.into_iter().find(|strength| strength.label() == text)
    }

    /// 交给模型的改写力度说明。
    pub fn guidance(self) -> &'static str {
        match self {
            Strength::Minimal => "只改最刺眼的一两处，其余尽量保持原样。",
            Strength::Light => "改动少数句子，大部分保持原样。",
            Strength::Medium => "明显改写有 AI 痕迹的句子，其余保持原样。",
            Strength::Strong => "放手改写：换句式、拆长句、删套话，只保留事实与情节。",
            Strength::Aggressive => "可以重写句子与段落顺序，只保留事实、人物行为和情节走向。",
        }
    }
}

/// AI 痕迹的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceKind {
    /// 破折号（`——`、`—`）。
    Dash,
    /// 连接词与副词堆砌（与此同时、不仅…而且、因此、所以、于是）。
    Connector,
    /// 惊喜词（仿佛、忽然、竟然、猛地）。
    Surprise,
    /// 套话与宣传腔（值得一提的是、总而言之、不禁、让人）。
    Cliché,
    /// 三段式排比（三个连续的短句结构相同）。
    Triad,
    /// 长句：超过 60 个字的句子读起来吃力。
    LongSentence,
}

impl TraceKind {
    /// 中文名。
    pub fn label(self) -> &'static str {
        match self {
            TraceKind::Dash => "破折号",
            TraceKind::Connector => "连接词堆砌",
            TraceKind::Surprise => "惊喜词",
            TraceKind::Cliché => "套话",
            TraceKind::Triad => "三段式",
            TraceKind::LongSentence => "长句",
        }
    }
}

/// 一处 AI 痕迹。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trace {
    /// 种类。
    #[serde(rename = "kind")]
    pub trace_kind: TraceKind,
    /// 命中位置的字符偏移（从 0 起）。
    #[serde(rename = "offset")]
    pub trace_offset: usize,
    /// 命中的文字。
    #[serde(rename = "text")]
    pub trace_text: String,
    /// 所在的句子。
    #[serde(rename = "sentence")]
    pub trace_sentence: String,
}

/// 一段文字的痕迹扫描结果。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    /// 全部命中，按位置排序。
    pub traces: Vec<Trace>,
    /// 字符数。
    #[serde(rename = "chars")]
    pub char_count: usize,
    /// 句数。
    #[serde(rename = "sentences")]
    pub sentence_count: usize,
}

impl Scan {
    /// 每一千字的痕迹数，保留一位小数（乘以 10 后取整）。
    pub fn density(&self) -> usize {
        if self.char_count == 0 {
            return 0;
        }
        self.traces.len() * 10_000 / self.char_count
    }

    /// 各类痕迹的数量：（种类，数量）。
    pub fn by_kind(&self) -> Vec<(TraceKind, usize)> {
        let mut out = Vec::new();
        for trace in &self.traces {
            match out.iter_mut().find(|(trace_kind, _)| *trace_kind == trace.trace_kind) {
                Some((_, count)) => *count += 1,
                None => out.push((trace.trace_kind, 1)),
            }
        }
        out
    }
}

const CONNECTORS: &[&str] = &[
    "与此同时",
    "不仅",
    "而且",
    "因此",
    "所以",
    "于是",
    "然而",
    "但是",
    "总而言之",
    "综上所述",
    "换句话说",
    "不可否认",
    "某种程度上",
];

const SURPRISE_WORDS: &[&str] = &[
    "仿佛", "宛如", "忽然", "猛地", "猛然", "竟然", "居然", "不禁", "霎时", "刹那",
];

const CLICHÉS: &[&str] = &[
    "值得一提的是",
    "不得不说",
    "让人不禁",
    "令人",
    "显而易见",
    "众所周知",
    "某种意义上",
    "在这一刻",
    "空气仿佛",
    "眼神中",
    "心中五味杂陈",
    "嘴角微微上扬",
    "眼中闪过一丝",
];

/// 扫描一段文字里的 AI 痕迹。
pub fn scan(text: &str) -> Scan {
    let chars: Vec<char> = text.chars().collect();
    let mut scan = Scan {
        traces: Vec::new(),
        char_count: chars.len(),
        sentence_count: 0,
    };
    for (start, end) in split_sentences(&chars) {
        let sentence: String = chars[start..end].iter().collect();
        let trimmed_start = start + sentence.chars().take_while(|c| c.is_whitespace()).count();
        let trimmed_end = end - sentence.chars().rev().take_while(|c| c.is_whitespace()).count();
        if trimmed_end <= trimmed_start {
            continue;
        }
        scan.sentence_count += 1;
        let body: String = chars[trimmed_start..trimmed_end].iter().collect();
        let mut hits: Vec<Trace> = Vec::new();
        let count = body.chars().count();
        if count > 60 {
            hits.push(Trace {
                trace_kind: TraceKind::LongSentence,
                trace_offset: trimmed_start,
                trace_text: head(&body, 20),
                trace_sentence: body.clone(),
            });
        }
        for word in CONNECTORS {
            push_hits(
                &mut hits,
                &chars,
                trimmed_start,
                trimmed_end,
                word,
                TraceKind::Connector,
                &body,
            );
        }
        for word in SURPRISE_WORDS {
            push_hits(
                &mut hits,
                &chars,
                trimmed_start,
                trimmed_end,
                word,
                TraceKind::Surprise,
                &body,
            );
        }
        for word in CLICHÉS {
            push_hits(
                &mut hits,
                &chars,
                trimmed_start,
                trimmed_end,
                word,
                TraceKind::Cliché,
                &body,
            );
        }
        dash_hits(&mut hits, &chars, trimmed_start, trimmed_end, &body);
        if is_triad(&body) {
            hits.push(Trace {
                trace_kind: TraceKind::Triad,
                trace_offset: trimmed_start,
                trace_text: head(&body, 20),
                trace_sentence: body.clone(),
            });
        }
        hits.sort_by_key(|trace| trace.trace_offset);
        hits.dedup_by(|a, b| a.trace_offset == b.trace_offset && a.trace_kind == b.trace_kind);
        scan.traces.extend(hits);
    }
    scan
}

/// 连续的破折号算一处。
fn dash_hits(hits: &mut Vec<Trace>, chars: &[char], start: usize, end: usize, sentence: &str) {
    let is_dash = |c: char| c == '\u{2014}' || c == '\u{2013}';
    let mut i = start;
    while i < end {
        if !is_dash(chars[i]) {
            i += 1;
            continue;
        }
        let run = i;
        while i < end && is_dash(chars[i]) {
            i += 1;
        }
        hits.push(Trace {
            trace_kind: TraceKind::Dash,
            trace_offset: run,
            trace_text: chars[run..i].iter().collect(),
            trace_sentence: sentence.to_owned(),
        });
    }
}

fn push_hits(
    hits: &mut Vec<Trace>,
    chars: &[char],
    start: usize,
    end: usize,
    needle: &str,
    trace_kind: TraceKind,
    sentence: &str,
) {
    let window: String = chars[start..end].iter().collect();
    let mut from = 0;
    while let Some(found) = window[from..].find(needle) {
        let byte_at = from + found;
        let trace_offset = start + window[..byte_at].chars().count();
        hits.push(Trace {
            trace_kind,
            trace_offset,
            trace_text: needle.to_owned(),
            trace_sentence: sentence.to_owned(),
        });
        from = byte_at + needle.len();
    }
}

/// 把文字切成句子：句末标点之后是下一句的开头。
fn split_sentences(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '。' | '！' | '？' | '!' | '?' | '\n' | '；' | ';') {
            if start <= i {
                out.push((start, i + 1));
            }
            start = i + 1;
        }
    }
    if start < chars.len() {
        out.push((start, chars.len()));
    }
    out
}

/// 是否是三段式：恰好三个短分句，长度相近，并且三个分句共用同一个句式骨架。
/// 骨架是三个分句里同一个字（不是各自的首字），位置相差不超过一：「他很冷，他很累，他很怕」共用「很」。
/// 只是三个短句、没有共同骨架的（「他站起来，走到门口，推开门」）不算。
fn is_triad(sentence: &str) -> bool {
    let parts: Vec<&str> = sentence
        .split(['，', '、', '；'])
        .map(str::trim)
        .map(|part| part.trim_end_matches(['。', '！', '？', '!', '?', '…']))
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() != 3 {
        return false;
    }
    let columns: Vec<Vec<char>> = parts.iter().map(|part| part.chars().collect()).collect();
    let lengths: Vec<usize> = columns.iter().map(Vec::len).collect();
    let shortest = lengths.iter().copied().min().unwrap_or(0);
    let longest = lengths.iter().copied().max().unwrap_or(0);
    if shortest < 3 || longest > 12 || longest - shortest > 2 {
        return false;
    }
    columns[0].iter().enumerate().skip(1).any(|(index, &shared)| {
        columns[1..].iter().all(|part| {
            part.iter()
                .enumerate()
                .skip(1)
                .any(|(other, &c)| c == shared && other.abs_diff(index) <= 1)
        })
    })
}

/// 消痕的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Humanized {
    /// 改写后的文字。
    pub humanized_text: String,
    /// 改写前的痕迹。
    pub scan_before: Scan,
    /// 改写后的痕迹。
    pub scan_after: Scan,
}

/// 消痕：先扫描，再让模型按命中的句子改写，最后验收。`events` 收到模型输出的增量。
/// # Errors
/// 模型调用失败。
#[allow(clippy::too_many_arguments)]
pub fn humanize(
    text: &str,
    strength: Strength,
    input: &ActionInput,
    model: &dyn ChatModel,
    model_name: &str,
    temperature: Option<f32>,
    cancel: &AtomicBool,
    events: &mut dyn FnMut(StreamEvent),
) -> Result<Humanized> {
    let scan_before = scan(text);
    let mut request_input = input.clone();
    request_input.selected_text = text.to_owned();
    let mut system = system_prompt(ActionKind::Humanize, &request_input);
    system.push_str(&format!("\n\n改写力度：{} {}", strength.label(), strength.guidance()));
    let mut user = user_message(ActionKind::Humanize, &request_input);
    if scan_before.traces.is_empty() {
        user.push_str("\n\n扫描没有发现明显的 AI 痕迹：只做轻微的顺句，不要大改。");
    } else {
        user.push_str("\n\n扫描发现的 AI 痕迹（逐条改掉，保留句子的意思）：\n");
        for trace in scan_before.traces.iter().take(40) {
            user.push_str(&format!("- [{}] {}\n", trace.trace_kind.label(), trace.trace_sentence));
        }
    }
    let request = ChatRequest::new(model_name, vec![ChatMessage::user(user)]).system_prompt(system);
    let mut request = request;
    request.sampling_temperature = temperature;
    let mut streamed = String::new();
    let result = model.stream(&request, cancel, &mut |event| {
        if let StreamEvent::Text(chunk) = &event {
            streamed.push_str(chunk);
        }
        events(event);
    })?;
    let rewritten = if result.reply_message.message_content.trim().is_empty() {
        streamed.trim().to_owned()
    } else {
        result.reply_message.message_content.trim().to_owned()
    };
    let scan_after = scan(&rewritten);
    Ok(Humanized {
        humanized_text: rewritten,
        scan_before,
        scan_after,
    })
}

/// 取一段文字的开头 `max` 个字符。
fn head(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// 取一段文字的结尾 `max` 个字符。
fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    text.chars().skip(count.saturating_sub(max)).collect()
}
