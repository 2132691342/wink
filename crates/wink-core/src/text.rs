//! 中文本的统计与排版：[`stats`] 分类统计正文；[`typeset`] 按网文惯例整理正文（标点全角化、
//! 去掉中文之间的多余空格、合并空行、段首缩进）；[`chinese_number`] 把数字写成中文数字。
//! 这里的规则只动排版，不改字词。

use serde::{Deserialize, Serialize};

/// 一段正文的字数统计。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextStats {
    /// 中日韩字符数。
    pub cjk: usize,
    /// 拉丁词数（连续的字母算一个词）。
    pub latin_words: usize,
    /// 标点数（中英文标点都算）。
    pub punctuation: usize,
    /// 阿拉伯数字个数。
    pub digits: usize,
    /// 数字串数（连续的阿拉伯数字算一个词）。
    pub digit_runs: usize,
    /// 不含空白和标点的字符数。
    pub chars: usize,
    /// 空白字符数（空格、换行、制表符）。
    pub whitespace: usize,
    /// 段落数（非空行数）。
    pub paragraphs: usize,
}

impl TextStats {
    /// 「字数」：中日韩字符 + 拉丁词 + 数字串（连续的阿拉伯数字算一个词）。
    pub fn words(&self) -> usize {
        self.cjk + self.latin_words + self.digit_runs
    }

    /// 预估阅读分钟数：中文按每分钟 400 字，拉丁按每分钟 200 词。
    pub fn reading_minutes(&self) -> usize {
        let minutes = self.cjk as f64 / 400.0 + self.latin_words as f64 / 200.0;
        if minutes < 1.0 { 1 } else { minutes.ceil() as usize }
    }
}

/// 统计 `text`。
pub fn stats(text: &str) -> TextStats {
    let mut out = TextStats::default();
    let mut in_word = false;
    let mut in_digits = false;
    let mut digit_runs = 0usize;
    let mut paragraph_open = false;
    for c in text.chars() {
        if c.is_whitespace() {
            in_word = false;
            in_digits = false;
            out.whitespace += 1;
            if c == '\n' {
                paragraph_open = false;
            }
            continue;
        }
        if !paragraph_open {
            out.paragraphs += 1;
            paragraph_open = true;
        }
        if !is_punctuation(c) {
            out.chars += 1;
        }
        if is_cjk(c) {
            out.cjk += 1;
            in_word = false;
            in_digits = false;
        } else if c.is_alphabetic() {
            if !in_word {
                out.latin_words += 1;
            }
            in_word = true;
            in_digits = false;
        } else if c.is_ascii_digit() {
            if !in_digits {
                digit_runs += 1;
            }
            in_digits = true;
            in_word = false;
            out.digits += 1;
        } else if is_punctuation(c) {
            out.punctuation += 1;
            in_word = false;
            in_digits = false;
        }
    }
    out.digit_runs = digit_runs;
    out
}

/// 是否是中日韩文字（不含标点）。
pub fn is_cjk(c: char) -> bool {
    matches!(
        c,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2fa1f}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{ac00}'..='\u{d7af}'
    )
}

/// 是否是中日韩文字或全角标点。
pub fn is_cjk_wide(c: char) -> bool {
    is_cjk(c) || is_fullwidth_punctuation(c)
}

/// 全角标点。
pub fn is_fullwidth_punctuation(c: char) -> bool {
    matches!(
        c,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '？'
            | '！'
            | '“'
            | '”'
            | '‘'
            | '’'
            | '（'
            | '）'
            | '《'
            | '》'
            | '〈'
            | '〉'
            | '【'
            | '】'
            | '「'
            | '」'
            | '『'
            | '』'
            | '—'
            | '…'
            | '·'
            | '～'
            | '￥'
    )
}

/// 统计时算作标点的字符：ASCII 标点与全角标点。
pub fn is_punctuation(c: char) -> bool {
    c.is_ascii_punctuation() || is_fullwidth_punctuation(c)
}

/// 排版选项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypesetOptions {
    /// 段首缩进的全角空格数（0–8）。
    pub indent: usize,
    /// 段与段之间是否空一行。
    pub blank_between: bool,
    /// 把英文标点换成全角标点（中文语境）。
    pub fullwidth_punctuation: bool,
    /// 去掉中文字符之间的空格。
    pub squeeze_spaces: bool,
    /// 把 `...`、`。。。` 统一成 `……`，`--`、`—` 统一成 `——`。
    pub normalize_dashes: bool,
    /// 去掉每行末尾的空白。
    pub trim_lines: bool,
}

impl Default for TypesetOptions {
    fn default() -> TypesetOptions {
        TypesetOptions {
            indent: 2,
            blank_between: false,
            fullwidth_punctuation: true,
            squeeze_spaces: true,
            normalize_dashes: true,
            trim_lines: true,
        }
    }
}

impl TypesetOptions {
    /// 网文常见的排版：段首缩进两格、不空行、全角标点。
    pub fn web() -> TypesetOptions {
        TypesetOptions::default()
    }

    /// 剧本与对话多的文本：不缩进、段间空行。
    pub fn script() -> TypesetOptions {
        TypesetOptions {
            indent: 0,
            blank_between: true,
            ..TypesetOptions::default()
        }
    }
}

/// 按 `options` 整理 `text`，返回排好的正文。
///
/// 只动排版：标点、空白、缩进和空行；不增删任何字词。
pub fn typeset(text: &str, options: &TypesetOptions) -> String {
    let mut paragraphs = Vec::new();
    for line in text.lines() {
        let line = if options.trim_lines { line.trim_end() } else { line };
        if line.trim().is_empty() {
            continue;
        }
        let mut line = line.to_owned();
        if options.squeeze_spaces {
            line = squeeze(&line);
        }
        if options.fullwidth_punctuation {
            line = fullwidth(&line);
        }
        if options.normalize_dashes {
            line = normalize(&line);
        }
        paragraphs.push(line.trim().to_owned());
    }
    let indent = "\u{3000}".repeat(options.indent.min(8));
    let mut out = String::with_capacity(text.len() + paragraphs.len() * (indent.len() + 2));
    for (i, paragraph) in paragraphs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
            if options.blank_between {
                out.push('\n');
            }
        }
        out.push_str(&indent);
        out.push_str(paragraph);
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// 去掉中文字符之间的空格，以及中文与标点之间的空格。
fn squeeze(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == ' ' || c == '\t' {
            let before = i.checked_sub(1).map(|j| chars[j]);
            let after = chars.get(i + 1).copied();
            let droppable = |x: Option<char>| x.is_some_and(is_cjk_wide);
            if droppable(before) && droppable(after) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// 一段连续标点之前或之后紧挨着的是否是中文。
fn beside_cjk(chars: &[char], start: usize, end: usize) -> bool {
    let before = start.checked_sub(1).map(|j| chars[j]);
    let after = chars.get(end).copied();
    before.is_some_and(is_cjk_wide) || after.is_some_and(is_cjk_wide)
}

/// 把中文语境里的英文标点换成全角标点；数字与英文之间的标点保持原样。
///
/// 相邻的英文标点算作一段：只要这一段的前后紧挨着中文，整段都换。
fn fullwidth(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + line.len() / 4);
    let mut double_open = true;
    let mut single_open = true;
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_punctuation() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while chars.get(i).is_some_and(|c| c.is_ascii_punctuation()) {
            i += 1;
        }
        if !beside_cjk(&chars, start, i) {
            out.extend(&chars[start..i]);
            continue;
        }
        for &c in &chars[start..i] {
            out.push(match c {
                ',' => '，',
                '.' => '。',
                ';' => '；',
                ':' => '：',
                '?' => '？',
                '!' => '！',
                '(' => '（',
                ')' => '）',
                '"' => {
                    let open = double_open;
                    double_open = !double_open;
                    if open { '\u{201c}' } else { '\u{201d}' }
                }
                '\'' => {
                    let open = single_open;
                    single_open = !single_open;
                    if open { '\u{2018}' } else { '\u{2019}' }
                }
                other => other,
            });
        }
    }
    out
}

/// 统一省略号与破折号：中文旁边的 `...` 与 `。。。` 写成两个省略号字符，`--` 与 `—` 写成两个破折号字符。
///
/// 英文与数字之间的标点不动。
fn normalize(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let is_ellipsis = matches!(c, '.' | '。');
        let is_dash = matches!(c, '-' | '—');
        if !is_ellipsis && !is_dash {
            out.push(c);
            i += 1;
            continue;
        }
        let start = i;
        while chars.get(i).is_some_and(|&c| c == chars[start]) {
            i += 1;
        }
        let run = &chars[start..i];
        let unified = if is_ellipsis {
            run.len() >= 2
        } else {
            run.contains(&'—') || run.len() >= 2
        };
        if unified && beside_cjk(&chars, start, i) {
            out.push_str(if is_ellipsis {
                "\u{2026}\u{2026}"
            } else {
                "\u{2014}\u{2014}"
            });
        } else {
            out.extend(run);
        }
    }
    out
}

/// 把 0–99999 的整数写成中文数字：`12` → `十二`，`105` → `一百零五`，`2024` → `二千零二十四`。
///
/// 0 写作「零」；超过范围时退回阿拉伯数字。
pub fn chinese_number(n: u64) -> String {
    if n > 99_999 {
        return n.to_string();
    }
    if n == 0 {
        return "零".to_owned();
    }
    const DIGITS: [&str; 10] = ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"];
    const UNITS: [&str; 5] = ["", "十", "百", "千", "万"];
    let digits: Vec<u8> = n.to_string().bytes().map(|b| b - b'0').collect();
    let len = digits.len();
    let mut out = String::new();
    let mut zero_pending = false;
    for (i, &d) in digits.iter().enumerate() {
        let unit = len - 1 - i;
        if d == 0 {
            zero_pending = !out.is_empty();
            continue;
        }
        if zero_pending {
            out.push('零');
            zero_pending = false;
        }
        out.push_str(DIGITS[usize::from(d)]);
        out.push_str(UNITS[unit]);
    }
    // 「一十」开头时省去「一」。
    if let Some(rest) = out.strip_prefix("一十") {
        out = format!("十{rest}");
    }
    out
}

/// 章节编号的写法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberStyle {
    /// 中文数字：`第十二章`
    #[default]
    Chinese,
    /// 阿拉伯数字：`第12章`
    Arabic,
    /// 不编号
    None,
}

/// 生成章节标题：`第{n}章 {title}`（卷用「第{n}卷」，番外用「番外 {n}」）。
pub fn chapter_heading(number: u64, title: &str, style: NumberStyle, kind: &str) -> String {
    let title = title.trim();
    let number = match style {
        NumberStyle::Chinese => chinese_number(number),
        NumberStyle::Arabic => number.to_string(),
        NumberStyle::None => return title.to_owned(),
    };
    let prefix = match kind {
        "卷" => format!("第{number}卷"),
        "番外" => format!("番外{number}"),
        _ => format!("第{number}章"),
    };
    if title.is_empty() {
        prefix
    } else {
        format!("{prefix} {title}")
    }
}

/// 导出章节标题时使用的对齐方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadingAlign {
    /// 居中（标题前后加全角空格）。
    #[default]
    Center,
    /// 顶格。
    Left,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_count_each_kind() {
        let stats = stats("你好，世界！Hello world 2024年。\n\n第二段。");
        assert_eq!(stats.cjk, 8, "{stats:?}");
        assert_eq!(stats.latin_words, 2, "{stats:?}");
        assert_eq!(stats.digits, 4, "{stats:?}");
        assert_eq!(stats.digit_runs, 1, "{stats:?}");
        assert_eq!(stats.punctuation, 4, "{stats:?}");
        assert_eq!(stats.chars, 8 + 10 + 4, "{stats:?}");
        assert_eq!(stats.paragraphs, 2, "{stats:?}");
        assert_eq!(stats.words(), 8 + 2 + 1);
    }

    #[test]
    fn stats_count_separate_number_runs() {
        let stats = stats("3.14 和 1,000");
        assert_eq!(stats.digit_runs, 4, "{stats:?}");
        assert_eq!(stats.cjk, 1, "{stats:?}");
        assert_eq!(stats.words(), 1 + 4);
    }

    #[test]
    fn stats_of_empty_text_are_zero() {
        let stats = stats("   \n\t\n");
        assert_eq!(stats.words(), 0);
        assert_eq!(stats.paragraphs, 0);
        assert_eq!(stats.chars, 0);
        assert_eq!(stats.whitespace, 6);
        assert_eq!(stats.reading_minutes(), 1);
    }

    #[test]
    fn reading_minutes_use_chinese_speed() {
        assert_eq!(stats(&"字".repeat(400)).reading_minutes(), 1);
        assert_eq!(stats(&"字".repeat(401)).reading_minutes(), 2);
        assert_eq!(stats("word ").reading_minutes(), 1);
    }

    #[test]
    fn typeset_indents_and_drops_blank_lines() {
        let out = typeset("  第一段  \n\n\n   \n第二段", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}第一段\n\u{3000}\u{3000}第二段\n");
    }

    #[test]
    fn typeset_can_keep_blank_lines_and_skip_indent() {
        let out = typeset("甲\n\n乙", &TypesetOptions::script());
        assert_eq!(out, "甲\n\n乙\n");
    }

    #[test]
    fn typeset_converts_punctuation_in_chinese_context_only() {
        let out = typeset("他说,你好.然后呢?是3.14,不是1,000", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}他说，你好。然后呢？是3.14，不是1,000\n");
        let out = typeset("Hello, world. 是吧?", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}Hello, world. 是吧？\n");
    }

    #[test]
    fn typeset_alternates_quotes() {
        let out = typeset("\"甲\"和\"乙\"", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}“甲”和“乙”\n");
    }

    #[test]
    fn typeset_squeezes_spaces_between_chinese_only() {
        let out = typeset("你 好 世 界 a b", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}你好世界 a b\n");
    }

    #[test]
    fn typeset_normalizes_ellipsis_and_dash() {
        let out = typeset("等等...然后--算了—真的", &TypesetOptions::web());
        assert_eq!(
            out,
            "\u{3000}\u{3000}等等\u{2026}\u{2026}然后\u{2014}\u{2014}算了\u{2014}\u{2014}真的\n"
        );
        let out = typeset("嗯。。。", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}嗯\u{2026}\u{2026}\n");
        // 英文与数字之间的标点不动。
        let out = typeset("Wait... what? 3.14 a-b —", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}Wait... what? 3.14 a-b —\n");
    }

    #[test]
    fn typeset_converts_a_whole_run_next_to_chinese() {
        let out = typeset("他说!?真的...吗", &TypesetOptions::web());
        assert_eq!(out, "\u{3000}\u{3000}他说！？真的\u{2026}\u{2026}吗\n");
    }

    #[test]
    fn typeset_keeps_every_character() {
        let source = "甲,乙.丙";
        let out = typeset(source, &TypesetOptions::web());
        for c in ['甲', '乙', '丙'] {
            assert!(out.contains(c));
        }
        let mut options = TypesetOptions::web();
        options.fullwidth_punctuation = false;
        options.squeeze_spaces = false;
        options.normalize_dashes = false;
        options.indent = 0;
        assert_eq!(typeset(source, &options), "甲,乙.丙\n");
    }

    #[test]
    fn typeset_of_empty_text_is_empty() {
        assert_eq!(typeset("", &TypesetOptions::web()), "");
        assert_eq!(typeset("\n \n", &TypesetOptions::web()), "");
    }

    #[test]
    fn typeset_indent_is_capped_at_eight() {
        let options = TypesetOptions {
            indent: 20,
            ..TypesetOptions::web()
        };
        let out = typeset("甲", &options);
        assert_eq!(out.matches('\u{3000}').count(), 8);
    }

    #[test]
    fn chinese_numbers_follow_the_reading() {
        assert_eq!(chinese_number(0), "零");
        assert_eq!(chinese_number(7), "七");
        assert_eq!(chinese_number(10), "十");
        assert_eq!(chinese_number(12), "十二");
        assert_eq!(chinese_number(20), "二十");
        assert_eq!(chinese_number(105), "一百零五");
        assert_eq!(chinese_number(1000), "一千");
        assert_eq!(chinese_number(2024), "二千零二十四");
        assert_eq!(chinese_number(10_000), "一万");
        assert_eq!(chinese_number(100_000), "100000");
    }

    #[test]
    fn chapter_headings_use_the_number_style() {
        assert_eq!(chapter_heading(12, "开端", NumberStyle::Chinese, "章"), "第十二章 开端");
        assert_eq!(chapter_heading(12, "开端", NumberStyle::Arabic, "章"), "第12章 开端");
        assert_eq!(chapter_heading(3, "", NumberStyle::Chinese, "卷"), "第三卷");
        assert_eq!(
            chapter_heading(2, "后日谈", NumberStyle::Chinese, "番外"),
            "番外二 后日谈"
        );
        assert_eq!(chapter_heading(2, "后日谈", NumberStyle::None, "章"), "后日谈");
    }
}
