//! SSE 流的读取。四个协议都靠它读增量，所以这里定的是共同约定：事件怎么切、字段怎么取、
//! 取消什么时候生效、坏数据怎么报。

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

/// 事件按空行切开；流末尾没有空行时最后一个事件也要交出来。
///
/// 只有名字没有数据不算事件，下一个事件不沿用上一个的名字。
#[test]
fn events_split_on_blank_lines_and_keep_their_names() {
    let events = collect("data: {\"a\":1}\n\ndata: {\"b\":2}\n\n");
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0],
        SseEvent {
            event_name: String::new(),
            event_data: "{\"a\":1}".to_owned()
        }
    );
    assert_eq!(events[1].event_data, "{\"b\":2}");

    let events = collect("data: one\ndata: two\n");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_data, "one\ntwo");

    let events = collect("event: content_block_delta\ndata: {\"x\":1}\n\nevent: message_stop\ndata: {}\n\n");
    assert_eq!(events[0].event_name, "content_block_delta");
    assert_eq!(events[0].event_data, "{\"x\":1}");
    assert_eq!(events[1].event_name, "message_stop");

    assert!(collect("event: ping\n\n").is_empty(), "只有名字不算事件");
    let events = collect("event: a\n\nevent: b\ndata: x\n\n");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_name, "b");
}

/// 行格式的细节：CRLF、注释行、别的字段、冒号后没有空格、名字像 data 的字段。
#[test]
fn line_format_details_are_tolerated() {
    let events = collect(": keep-alive\r\nevent: message\r\nid: 7\r\ndata: hello\r\n\r\ndata: bye\r\n\r\n");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_name, "message");
    assert_eq!(events[0].event_data, "hello");
    assert_eq!(events[1].event_data, "bye");

    assert_eq!(collect("data:x\n\n")[0].event_data, "x", "冒号后没有空格也认");
    assert!(collect("database: x\n\n").is_empty(), "名字像 data 的字段不是 data");
    assert!(collect("").is_empty());
    assert!(collect("\n\n\n").is_empty());
}

/// 出错与取消：取消标志置位就停，非 UTF-8 是解析错误；JSON 数据跳过结束标记。
#[test]
fn reading_stops_on_cancel_and_reports_bad_data() {
    let cancel = AtomicBool::new(true);
    let result = events("data: x\n\n".as_bytes(), &cancel, |_| Ok(()));
    assert!(matches!(result, Err(wink_ai::Error::Cancelled)));

    let result = events([0xff, 0xfe, b'\n'].as_slice(), &AtomicBool::new(false), |_| Ok(()));
    assert!(matches!(result, Err(wink_ai::Error::Parse(_))));

    assert_eq!(json_data("[DONE]").unwrap(), None);
    assert_eq!(json_data("  ").unwrap(), None);
    assert_eq!(json_data(" {\"a\":1} ").unwrap(), Some(serde_json::json!({ "a": 1 })));
    assert!(json_data("{oops").is_err());

    // 截断按字符算，不是按字节。
    assert_eq!(truncate("你好世界", 4), "你好世界");
    assert_eq!(truncate("你好世界", 2), "你好…");
}
