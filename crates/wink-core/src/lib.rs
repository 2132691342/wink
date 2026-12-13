//! wink 的领域模型与纯文本工具：叙事数据（[`model`]）、AI 数据（[`ai`]）、对话报文（[`chat`]）、
//! 中文统计与排版（[`text`]）、`SKILL.md` 解析（[`skill`]）；存储在 `wink-store`，网络在 `wink-ai`，
//! 提示词与工具循环在 `wink-agent`，界面在 `wink-app`。标识是 [`Id`]（`i64`），时间戳是 Unix 毫秒。

pub mod ai;
pub mod chat;
mod error;
pub mod model;
pub mod skill;
pub mod text;

pub use error::{Error, Result};

/// 数据库里的标识：自增的 `INTEGER PRIMARY KEY`。
pub type Id = i64;

/// 当前时间，Unix 毫秒。
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 把以 `,` 分隔的标签列表拆成各项，去掉首尾空白并丢弃空项。
pub fn split_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 把标签列表拼成以 `, ` 分隔的文本。
pub fn join_list(items: &[String]) -> String {
    items.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_round_trip_without_empty_items() {
        let items = split_list(" 玄幻 , , 热血,群像 ");
        assert_eq!(items, ["玄幻", "热血", "群像"]);
        assert_eq!(join_list(&items), "玄幻, 热血, 群像");
        assert!(split_list(" , ").is_empty());
    }

    #[test]
    fn timestamps_are_after_2020() {
        assert!(now_ms() > 1_577_836_800_000);
    }
}
