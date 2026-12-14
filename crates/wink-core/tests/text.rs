//! 中文正文的统计、排版与编号。
//!
//! 排版是纯函数，改一个字就等于改全书，所以规则一次定清、整组一起验。

use wink_core::text::{HeadingAlign, NumberStyle, TypesetOptions, chapter_heading, chinese_number, stats, typeset};

/// 字数口径：中文按字、拉丁按词、连续数字串按一个词，空白与标点分别计数。
///
/// 阅读时长按中文速度估，不足一分钟按一分钟。
#[test]
fn word_counts_follow_the_chinese_reading() {
    let counted = stats("你好，世界！Hello world 2024年。\n\n第二段。");
    assert_eq!(counted.cjk, 8, "{counted:?}");
    assert_eq!(counted.latin_words, 2, "{counted:?}");
    assert_eq!(counted.digits, 4, "{counted:?}");
    assert_eq!(counted.digit_runs, 1, "{counted:?}");
    assert_eq!(counted.punctuation, 4, "{counted:?}");
    assert_eq!(counted.chars, 8 + 10 + 4, "{counted:?}");
    assert_eq!(counted.paragraphs, 2, "{counted:?}");
    assert_eq!(counted.words(), 8 + 2 + 1);

    // 数字串按词算：`3.14 和 1,000` 是四个词，不是八个字符。
    let numbers = stats("3.14 和 1,000");
    assert_eq!(numbers.digit_runs, 4, "{numbers:?}");
    assert_eq!(numbers.cjk, 1, "{numbers:?}");
    assert_eq!(numbers.words(), 1 + 4);

    // 空白文本全是零，阅读时长至少一分钟。
    let blank = stats("   \n\t\n");
    assert_eq!(blank.words(), 0);
    assert_eq!(blank.paragraphs, 0);
    assert_eq!(blank.chars, 0);
    assert_eq!(blank.whitespace, 6);
    assert_eq!(blank.reading_minutes(), 1);

    assert_eq!(stats(&"字".repeat(400)).reading_minutes(), 1);
    assert_eq!(stats(&"字".repeat(401)).reading_minutes(), 2);
    assert_eq!(stats("word ").reading_minutes(), 1);
}

/// 网文排版：段首缩进、合并空行、中文上下文的标点全角化、引号交替、压掉中文间的空格。
///
/// 只动格式，不增删字词；英文与数字之间的标点保持原样。
#[test]
fn web_typesetting_normalizes_only_chinese_context() {
    assert_eq!(
        typeset("  第一段  \n\n\n   \n第二段", &TypesetOptions::web()),
        "\u{3000}\u{3000}第一段\n\u{3000}\u{3000}第二段\n"
    );

    // 全角化只发生在中文旁；英文句子里只转中文那一半。
    assert_eq!(
        typeset("他说,你好.然后呢?是3.14,不是1,000", &TypesetOptions::web()),
        "\u{3000}\u{3000}他说，你好。然后呢？是3.14，不是1,000\n"
    );
    assert_eq!(
        typeset("Hello, world. 是吧?", &TypesetOptions::web()),
        "\u{3000}\u{3000}Hello, world. 是吧？\n"
    );

    // 成对引号交替。
    assert_eq!(
        typeset("\"甲\"和\"乙\"", &TypesetOptions::web()),
        "\u{3000}\u{3000}“甲”和“乙”\n"
    );

    // 只压中文之间的空格。
    assert_eq!(
        typeset("你 好 世 界 a b", &TypesetOptions::web()),
        "\u{3000}\u{3000}你好世界 a b\n"
    );

    // 省略号与破折号统一，同样只对中文上下文生效。
    assert_eq!(
        typeset("等等...然后--算了—真的", &TypesetOptions::web()),
        "\u{3000}\u{3000}等等\u{2026}\u{2026}然后\u{2014}\u{2014}算了\u{2014}\u{2014}真的\n"
    );
    assert_eq!(
        typeset("嗯。。。", &TypesetOptions::web()),
        "\u{3000}\u{3000}嗯\u{2026}\u{2026}\n"
    );
    assert_eq!(
        typeset("Wait... what? 3.14 a-b —", &TypesetOptions::web()),
        "\u{3000}\u{3000}Wait... what? 3.14 a-b —\n"
    );

    // 紧跟中文后的整段标点一起转全角。
    assert_eq!(
        typeset("他说!?真的...吗", &TypesetOptions::web()),
        "\u{3000}\u{3000}他说！？真的\u{2026}\u{2026}吗\n"
    );
}

/// 排版的边界：剧本模式不缩进、空文本排完还是空的、缩进封顶八格、关掉规则就原样。
#[test]
fn typesetting_edge_cases_hold() {
    assert_eq!(typeset("甲\n\n乙", &TypesetOptions::script()), "甲\n\n乙\n");

    assert_eq!(typeset("", &TypesetOptions::web()), "");
    assert_eq!(typeset("\n \n", &TypesetOptions::web()), "");

    let deep = TypesetOptions {
        indent: 20,
        ..TypesetOptions::web()
    };
    assert_eq!(typeset("甲", &deep).matches('\u{3000}').count(), 8);

    // 全部规则关掉时只加行尾换行。
    let mut plain = TypesetOptions::web();
    plain.fullwidth_punctuation = false;
    plain.squeeze_spaces = false;
    plain.normalize_dashes = false;
    plain.indent = 0;
    assert_eq!(typeset("甲,乙.丙", &plain), "甲,乙.丙\n");
}

/// 中文数字按位读，超出范围退回阿拉伯数字；章节标题按卷 / 章 / 番外各用各的说法。
#[test]
fn numbers_and_headings_follow_the_style() {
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

    assert_eq!(chapter_heading(12, "开端", NumberStyle::Chinese, "章"), "第十二章 开端");
    assert_eq!(chapter_heading(12, "开端", NumberStyle::Arabic, "章"), "第12章 开端");
    assert_eq!(chapter_heading(3, "", NumberStyle::Chinese, "卷"), "第三卷");
    assert_eq!(
        chapter_heading(2, "后日谈", NumberStyle::Chinese, "番外"),
        "番外二 后日谈"
    );
    assert_eq!(chapter_heading(2, "后日谈", NumberStyle::None, "章"), "后日谈");

    // 标题对齐默认居中，只影响排版，不影响编号。
    assert_eq!(HeadingAlign::default(), HeadingAlign::Center);
}
