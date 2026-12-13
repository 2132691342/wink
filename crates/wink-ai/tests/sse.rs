//! SSE 流的读取。
//!
//! 四个协议都靠它读增量，所以这里定的是共同约定：事件怎么切、字段怎么取、
//! 取消什么时候生效。

use std::sync::atomic::AtomicBool;

use wink_ai::sse::{SseEvent, events, json_data, truncate};

/// 读一段流，收集所有事件。
fn collect(text: &str) -> Vec<SseEvent> {
    let mut out = Vec::new();
    events(text.as_bytes(), &AtomicBool::new(false), |event| {
        out.push(event);
        Ok(())
    })
    .unwrap();
    out
}

/// 事件按空行切开。
#[test]
fn events_are_split_on_blank_lines() {
    let events = collect("data: {\"a\":1}\n\ndata: {\"b\":2}\n\n");
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0],
        SseEvent {
            event_name: String::new(),
            data: "{\"a\":1}".to_owned()
        }
    );
    assert_eq!(events[1].data, "{\"b\":2}");
}

/// 流末尾没有空行时，最后一个事件也要交出来。
#[test]
fn a_stream_without_a_final_blank_line_still_yields_its_last_event() {
    let events = collect("data: one\ndata: two\n");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].data, "one\ntwo");
}

/// 事件名跟着数据走。
#[test]
fn event_names_travel_with_their_data() {
    let events = collect("event: content_block_delta\ndata: {\"x\":1}\n\nevent: message_stop\ndata: {}\n\n");
    assert_eq!(events[0].event_name, "content_block_delta");
    assert_eq!(events[0].data, "{\"x\":1}");
    assert_eq!(events[1].event_name, "message_stop");
}

/// 只有名字没有数据不算事件；下一个事件的名字不沿用上一个。
#[test]
fn a_name_without_data_is_not_an_event() {
    assert!(collect("event: ping\n\n").is_empty());
    let events = collect("event: a\n\nevent: b\ndata: x\n\n");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_name, "b");
}

/// 换行符、注释行与别的字段都要正确处理。
#[test]
fn crlf_line_endings_and_other_fields_are_handled() {
    let events = collect(": keep-alive\r\nevent: message\r\nid: 7\r\ndata: hello\r\n\r\ndata: bye\r\n\r\n");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_name, "message");
    assert_eq!(events[0].data, "hello");
    assert_eq!(events[1].data, "bye");
}

/// 冒号后没有空格时内容照样保留。
#[test]
fn a_data_line_without_a_space_after_the_colon_keeps_its_content() {
    assert_eq!(collect("data:x\n\n")[0].data, "x");
}

/// 名字像 data 的字段不是 data。
#[test]
fn a_field_named_like_data_is_not_data() {
    assert!(collect("database: x\n\n").is_empty());
}

/// 空流没有事件。
#[test]
fn an_empty_stream_has_no_events() {
    assert!(collect("").is_empty());
    assert!(collect("\n\n\n").is_empty());
}

/// 取消标志置位后停止读取。
#[test]
fn reading_stops_when_cancelled() {
    let cancel = AtomicBool::new(true);
    let result = events("data: x\n\n".as_bytes(), &cancel, |_| Ok(()));
    assert!(matches!(result, Err(wink_ai::Error::Cancelled)));
}

/// 不是 UTF-8 的字节是解析错误。
#[test]
fn invalid_utf8_is_a_parse_error() {
    let result = events([0xff, 0xfe, b'\n'].as_slice(), &AtomicBool::new(false), |_| Ok(()));
    assert!(matches!(result, Err(wink_ai::Error::Parse(_))));
}

/// JSON 数据跳过结束标记与空行。
#[test]
fn json_data_skips_done_markers_and_empty_lines() {
    assert_eq!(json_data("[DONE]").unwrap(), None);
    assert_eq!(json_data("  ").unwrap(), None);
    assert_eq!(json_data(" {\"a\":1} ").unwrap(), Some(serde_json::json!({ "a": 1 })));
    assert!(json_data("{oops").is_err());
}

/// 截断按字符算，不是按字节。
#[test]
fn truncate_counts_characters_not_bytes() {
    assert_eq!(truncate("你好世界", 4), "你好世界");
    assert_eq!(truncate("你好世界", 2), "你好…");
}
