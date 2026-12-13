//! 工具参数的读取与审批摘要用到的格式化。

use serde_json::Value;
use wink_core::{Id, split_list};

/// 必填的字符串参数。
pub(crate) fn str_arg<'a>(args: &'a Value, arg_key: &str) -> super::ToolResult<&'a str> {
    args.get(arg_key)
        .and_then(Value::as_str)
        .ok_or_else(|| super::ToolError::Invalid(format!("缺少字符串参数 {arg_key}")))
}

/// 可选的字符串参数。
pub(crate) fn opt_str<'a>(args: &'a Value, arg_key: &str) -> Option<&'a str> {
    args.get(arg_key).and_then(Value::as_str)
}

/// 必填的整数参数。
pub(crate) fn id_arg(args: &Value, arg_key: &str) -> super::ToolResult<Id> {
    args.get(arg_key)
        .and_then(Value::as_i64)
        .ok_or_else(|| super::ToolError::Invalid(format!("缺少整数参数 {arg_key}")))
}

/// 可选的整数参数。
pub(crate) fn opt_id(args: &Value, arg_key: &str) -> Option<Id> {
    args.get(arg_key).and_then(Value::as_i64)
}

/// 可选的整数参数（不当作标识）。
pub(crate) fn opt_i64(args: &Value, arg_key: &str) -> Option<i64> {
    args.get(arg_key).and_then(Value::as_i64)
}

/// 可选的布尔参数。
pub(crate) fn opt_bool(args: &Value, arg_key: &str) -> Option<bool> {
    args.get(arg_key).and_then(Value::as_bool)
}

/// 字符串数组，或以逗号分隔的字符串。
pub(crate) fn string_list(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        Value::String(text) => split_list(text),
        _ => Vec::new(),
    }
}

/// 审批摘要里的文本：超过 40 个字符时截短。
pub(crate) fn display_text(args: &Value, arg_key: &str) -> String {
    let text = opt_str(args, arg_key).unwrap_or("?");
    if text.chars().count() > 40 {
        format!("{}…", text.chars().take(40).collect::<String>())
    } else {
        text.to_owned()
    }
}

/// 审批摘要里的标识。
pub(crate) fn id_text(args: &Value, arg_key: &str) -> String {
    opt_id(args, arg_key)
        .map(|id| id.to_string())
        .unwrap_or_else(|| "?".to_owned())
}

/// 审批摘要里的章节种类。
pub(crate) fn chapter_kind_text(args: &Value) -> &'static str {
    match args.get("chapter_kind").and_then(Value::as_str).unwrap_or("chapter") {
        "volume" => "卷",
        "extra" => "番外",
        _ => "章",
    }
}

/// 实体种类参数：人物单独建模，其余走 [`wink_core::model::EntityKind`]。
pub(crate) fn entity_kind(args: &Value, arg_key: &str) -> super::ToolResult<wink_core::model::EntityKind> {
    let text = str_arg(args, arg_key)?;
    match text {
        "character" => Ok(wink_core::model::EntityKind::Character),
        other => wink_core::model::EntityKind::from_key(other)
            .ok_or_else(|| super::ToolError::Invalid(format!("未知的实体种类 {other}"))),
    }
}

/// 把一组参数名换成中文名，用在审批摘要里。
pub(crate) fn field_labels(keys: &[&str]) -> String {
    const LABELS: [(&str, &str); 14] = [
        ("chapter_title", "标题"),
        ("chapter_outline", "章纲"),
        ("chapter_brief", "细纲"),
        ("chapter_content", "正文"),
        ("chapter_status", "进度"),
        ("chapter_tension", "张力"),
        ("chapter_emotion", "情绪"),
        ("chapter_events", "事件"),
        ("outline_premise", "核心前提"),
        ("outline_goal", "主线目标"),
        ("outline_conflict", "核心冲突"),
        ("outline_stakes", "赌注"),
        ("outline_payoff", "结局兑现"),
        ("outline_remark", "备注"),
    ];
    let labels: Vec<&str> = keys
        .iter()
        .map(|arg_key| {
            LABELS
                .iter()
                .find(|(field, _)| field == arg_key)
                .map_or(*arg_key, |(_, label)| *label)
        })
        .collect();
    if labels.is_empty() {
        "（无）".to_owned()
    } else {
        labels.join("、")
    }
}

/// 参数里实际给出的字段名（值为空的忽略）。
pub(crate) fn present_keys<'a>(args: &'a Value, keys: &[&'a str]) -> Vec<&'a str> {
    keys.iter()
        .copied()
        .filter(|arg_key| args.get(*arg_key).is_some_and(|value| !value.is_null()))
        .collect()
}

/// 「新建」还是「修改」：参数里带标识时是修改。
pub(crate) fn upsert_verb(args: &Value, id_key: &str) -> &'static str {
    if args.get(id_key).is_some() { "修改" } else { "新建" }
}
