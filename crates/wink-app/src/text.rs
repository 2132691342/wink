//! 文字排版的辅助函数：字数、选区、对齐。
//!
//! 编辑器正文本身由 CPUI 的多行输入框绘制；这里只处理围绕它的计算。

use wink_core::text::{self, TextStats};

/// 一段正文的统计。
pub fn stats(content: &str) -> TextStats {
    text::stats(content)
}

/// 格式化字数：12345 → `1.2 万`。
pub fn format_words(words: usize) -> String {
    if words < 10_000 {
        words.to_string()
    } else {
        format!("{:.1} 万", words as f64 / 10_000.0)
    }
}

/// 把以字符计的选区换算成字节范围；`start`、`end` 按字符计数，越界时截断到文本末尾。
#[cfg_attr(not(test), allow(dead_code))]
pub fn char_range_to_bytes(content: &str, start: usize, end: usize) -> std::ops::Range<usize> {
    let byte_at = |index: usize| {
        content
            .char_indices()
            .nth(index)
            .map_or(content.len(), |(byte, _)| byte)
    };
    let from = byte_at(start);
    // 起止颠倒或相等时是空选区，位置在起点。
    if start >= end { from..from } else { from..byte_at(end) }
}

/// 选区里的文字；空选区返回 `None`。
#[cfg_attr(not(test), allow(dead_code))]
pub fn selection(content: &str, range: std::ops::Range<usize>) -> Option<&str> {
    content.get(range).filter(|text| !text.is_empty())
}

/// 一句话摘要：取前 `max` 个字符。
pub fn excerpt(content: &str, max: usize) -> String {
    let trimmed = content.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(max).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 一万字以上用「万」表示。
    #[test]
    fn word_counts_use_wan_above_ten_thousand() {
        assert_eq!(format_words(0), "0");
        assert_eq!(format_words(9999), "9999");
        assert_eq!(format_words(10_000), "1.0 万");
        assert_eq!(format_words(123_456), "12.3 万");
    }

    /// 选区按字符给、按字节取：越界截断，起止颠倒视为空选区。
    #[test]
    fn character_ranges_map_to_byte_ranges() {
        let content = "你好，世界";
        assert_eq!(char_range_to_bytes(content, 0, 2), 0..6);
        assert_eq!(char_range_to_bytes(content, 2, 5), 6..15);
        assert_eq!(char_range_to_bytes(content, 5, 5), content.len()..content.len());
        // 越界时截断到末尾。
        assert_eq!(char_range_to_bytes(content, 3, 99), 9..content.len());
        assert_eq!(char_range_to_bytes(content, 99, 100), content.len()..content.len());
        // 起止颠倒时视为空选区，位置在起点。
        assert_eq!(char_range_to_bytes(content, 4, 2), 12..12);
    }

    /// 按字节范围取选区；空选区与越界返回 `None`。
    #[test]
    fn a_selection_is_taken_by_byte_range() {
        let content = "你好，世界";
        assert_eq!(selection(content, 0..6), Some("你好"));
        assert_eq!(selection(content, 6..6), None);
        assert_eq!(selection(content, 0..999), None);
    }

    /// 摘要去掉首尾空白，超长时截断并加省略号。
    #[test]
    fn excerpts_are_trimmed_and_cut() {
        assert_eq!(excerpt("  短文  ", 10), "短文");
        assert_eq!(excerpt("一二三四五六", 3), "一二三…");
    }

    /// 选区的字数统计与正文一致。
    #[test]
    fn stats_count_the_selection() {
        let stats = stats("你好，世界！");
        assert_eq!(stats.cjk, 4);
        assert_eq!(stats.words(), 4);
    }
}
