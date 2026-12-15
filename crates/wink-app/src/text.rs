//! 文字辅助：字数格式化与摘要。
//!
//! 编辑器正文由 CPUI 的多行输入框绘制；这里只处理围绕它的计算。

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
