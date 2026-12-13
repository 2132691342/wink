//! 中文正文的统计、排版与编号。
//!
//! 排版是纯函数，改一个字就等于改全书，所以规则一次定清、逐条钉死。

use wink_core::text::{HeadingAlign, NumberStyle, TypesetOptions, chapter_heading, chinese_number, stats, typeset};

/// 字数口径：中文按字、拉丁按词、连续数字串按一个词。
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

/// 数字串按词算：`3.14 和 1,000` 是四个词，不是八个字符。
#[test]
fn stats_count_separate_number_runs() {
    let stats = stats("3.14 和 1,000");
    assert_eq!(stats.digit_runs, 4, "{stats:?}");
    assert_eq!(stats.cjk, 1, "{stats:?}");
    assert_eq!(stats.words(), 1 + 4);
}

/// 空白文本的统计全是零，阅读时长至少算一分钟。
#[test]
fn stats_of_empty_text_are_zero() {
    let stats = stats("   \n\t\n");
    assert_eq!(stats.words(), 0);
    assert_eq!(stats.paragraphs, 0);
    assert_eq!(stats.chars, 0);
    assert_eq!(stats.whitespace, 6);
    assert_eq!(stats.reading_minutes(), 1);
}

/// 阅读时长按中文速度估，不足一分钟按一分钟。
#[test]
fn reading_minutes_use_chinese_speed() {
    assert_eq!(stats(&"字".repeat(400)).reading_minutes(), 1);
    assert_eq!(stats(&"字".repeat(401)).reading_minutes(), 2);
    assert_eq!(stats("word ").reading_minutes(), 1);
}

/// 网文排版：段首缩进两格、合并空行、去掉行尾空白。
#[test]
fn typeset_indents_and_drops_blank_lines() {
    let out = typeset("  第一段  \n\n\n   \n第二段", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}第一段\n\u{3000}\u{3000}第二段\n");
}

/// 剧本排版：不缩进、段间空行。
#[test]
fn typeset_can_keep_blank_lines_and_skip_indent() {
    let out = typeset("甲\n\n乙", &TypesetOptions::script());
    assert_eq!(out, "甲\n\n乙\n");
}

/// 全角化只发生在中文上下文里：中文旁的标点转全角，英文与数字之间的标点保持原样。
#[test]
fn typeset_converts_punctuation_in_chinese_context_only() {
    let out = typeset("他说,你好.然后呢?是3.14,不是1,000", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}他说，你好。然后呢？是3.14，不是1,000\n");
    let out = typeset("Hello, world. 是吧?", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}Hello, world. 是吧？\n");
}

/// 成对的引号交替转成中文引号。
#[test]
fn typeset_alternates_quotes() {
    let out = typeset("\"甲\"和\"乙\"", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}“甲”和“乙”\n");
}

/// 只压掉中文之间的空格，英文之间的空格留着。
#[test]
fn typeset_squeezes_spaces_between_chinese_only() {
    let out = typeset("你 好 世 界 a b", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}你好世界 a b\n");
}

/// 省略号与破折号统一成中文写法，同样只对中文上下文生效。
#[test]
fn typeset_normalizes_ellipsis_and_dash() {
    let out = typeset("等等...然后--算了—真的", &TypesetOptions::web());
    assert_eq!(
        out,
        "\u{3000}\u{3000}等等\u{2026}\u{2026}然后\u{2014}\u{2014}算了\u{2014}\u{2014}真的\n"
    );
    let out = typeset("嗯。。。", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}嗯\u{2026}\u{2026}\n");
    let out = typeset("Wait... what? 3.14 a-b —", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}Wait... what? 3.14 a-b —\n");
}

/// 紧跟在中文后的整段标点一起转全角。
#[test]
fn typeset_converts_a_whole_run_next_to_chinese() {
    let out = typeset("他说!?真的...吗", &TypesetOptions::web());
    assert_eq!(out, "\u{3000}\u{3000}他说！？真的\u{2026}\u{2026}吗\n");
}

/// 排版只动格式，不增删字词。
#[test]
fn typeset_keeps_every_character() {
    let source = "甲,乙.丙";
    let out = typeset(source, &TypesetOptions::web());
    for c in ['甲', '乙', '丙'] {
        assert!(out.contains(c), "丢了 {c}：{out}");
    }
    let mut options = TypesetOptions::web();
    options.fullwidth_punctuation = false;
    options.squeeze_spaces = false;
    options.normalize_dashes = false;
    options.indent = 0;
    assert_eq!(typeset(source, &options), "甲,乙.丙\n");
}

/// 空文本排完还是空的。
#[test]
fn typeset_of_empty_text_is_empty() {
    assert_eq!(typeset("", &TypesetOptions::web()), "");
    assert_eq!(typeset("\n \n", &TypesetOptions::web()), "");
}

/// 缩进最多八格，配置写错也撑不坏版面。
#[test]
fn typeset_indent_is_capped_at_eight() {
    let options = TypesetOptions {
        indent: 20,
        ..TypesetOptions::web()
    };
    let out = typeset("甲", &options);
    assert_eq!(out.matches('\u{3000}').count(), 8);
}

/// 中文数字按位读；超出范围退回阿拉伯数字。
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

/// 章节标题的编号样式：卷、章、番外各用各的说法。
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

/// 标题的对齐方式默认居中，只影响排版，不影响编号。
#[test]
fn heading_align_defaults_to_center() {
    assert_eq!(HeadingAlign::default(), HeadingAlign::Center);
}
