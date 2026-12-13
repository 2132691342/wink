//! SSE（Server-Sent Events）流的读取。
//!
//! 供应商的流式响应都按 `data: <一行 JSON>` 逐条发送，事件之间以空行分隔，Anthropic 另外用 `event:` 标明事件名；[`LineReader`] 切出完整的一行，[`next_event`] 把它解析成 [`SseEvent`]，读取时检查取消标志。

use std::io::{BufRead, Read};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::{Error, Result};

/// 流里的一项：事件名与 `data:` 字段的内容。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// `event:` 字段；没有时为空串。
    pub event_name: String,
    /// `data:` 之后的内容；多行 `data:` 以换行连接。
    pub data: String,
}

/// 把字节流切成行：行尾的 `\r\n` 与 `\n` 都去掉。
pub struct LineReader<R> {
    reader: std::io::BufReader<R>,
    buffer: Vec<u8>,
}

impl<R: Read> LineReader<R> {
    /// 包装一个字节流。
    pub fn new(reader: R) -> LineReader<R> {
        LineReader {
            reader: std::io::BufReader::new(reader),
            buffer: Vec::with_capacity(4096),
        }
    }

    /// 读下一行；流结束时返回 `Ok(None)`。
    /// # Errors
    /// 读取失败，或行不是合法的 UTF-8。
    pub fn next_line(&mut self) -> Result<Option<String>> {
        self.buffer.clear();
        let read = self
            .reader
            .read_until(b'\n', &mut self.buffer)
            .map_err(|error| Error::Http(error.to_string()))?;
        if read == 0 {
            return Ok(None);
        }
        let mut end = self.buffer.len();
        while end > 0 && (self.buffer[end - 1] == b'\n' || self.buffer[end - 1] == b'\r') {
            end -= 1;
        }
        let line = std::str::from_utf8(&self.buffer[..end])
            .map_err(|error| Error::Parse(format!("SSE 行不是 UTF-8：{error}")))?;
        Ok(Some(line.to_owned()))
    }
}

/// 一行的解析结果。
enum Line {
    /// 空行：上一个事件结束。
    Boundary,
    /// `data:` 行。
    Data(String),
    /// `event:` 行。
    Event(String),
    /// 其他字段（`id:`、`retry:`）、以 `:` 开头的注释、没有冒号的行：忽略。
    Other,
}

fn parse_line(line: &str) -> Line {
    if line.is_empty() {
        return Line::Boundary;
    }
    if line.starts_with(':') {
        return Line::Other;
    }
    let Some((field, value)) = line.split_once(':') else {
        return Line::Other;
    };
    // 冒号后的一个空格属于字段格式，不算内容。
    let value = value.strip_prefix(' ').unwrap_or(value);
    match field {
        "data" => Line::Data(value.to_owned()),
        "event" => Line::Event(value.to_owned()),
        _ => Line::Other,
    }
}

/// 从 `lines` 读出下一个事件；流结束时返回 `Ok(None)`；每行都检查 `cancel`。
/// # Errors
/// 读取失败、行不是 UTF-8，或请求被取消。
pub fn next_event<R: Read>(lines: &mut LineReader<R>, cancel: &AtomicBool) -> Result<Option<SseEvent>> {
    let mut event_name = String::new();
    let mut data: Option<String> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let Some(line) = lines.next_line()? else {
            return Ok(data.map(|data| SseEvent { event_name, data }));
        };
        match parse_line(&line) {
            Line::Boundary => {
                if let Some(data) = data.take() {
                    return Ok(Some(SseEvent { event_name, data }));
                }
                event_name.clear();
            }
            Line::Data(value) => match &mut data {
                Some(existing) => {
                    existing.push('\n');
                    existing.push_str(&value);
                }
                None => data = Some(value),
            },
            Line::Event(value) => event_name = value,
            Line::Other => {}
        }
    }
}

/// 一次读完 `reader` 里的全部事件，每读到一个就调用 `each`。
/// # Errors
/// 读取失败、行不是 UTF-8、请求被取消，或 `each` 返回的错误。
pub fn events<R: Read>(reader: R, cancel: &AtomicBool, mut each: impl FnMut(SseEvent) -> Result<()>) -> Result<()> {
    let mut lines = LineReader::new(reader);
    while let Some(event) = next_event(&mut lines, cancel)? {
        each(event)?;
    }
    Ok(())
}

/// 把 `text` 解析成 JSON 值；`[DONE]` 之类的非 JSON 内容返回 `Ok(None)`。
/// # Errors
/// 文本是 JSON 但格式不对。
pub fn json_data(text: &str) -> Result<Option<serde_json::Value>> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "[DONE]" {
        return Ok(None);
    }
    serde_json::from_str(trimmed)
        .map(Some)
        .map_err(|error| Error::Parse(format!("{error}：{}", truncate(trimmed, 200))))
}

/// 把过长的文本截短，用于错误信息。
pub fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect(text: &str) -> Vec<SseEvent> {
        let mut out = Vec::new();
        events(text.as_bytes(), &AtomicBool::new(false), |event| {
            out.push(event);
            Ok(())
        })
        .unwrap();
        out
    }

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

    #[test]
    fn a_stream_without_a_final_blank_line_still_yields_its_last_event() {
        let events = collect("data: one\ndata: two\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].data, "one\ntwo");
    }

    #[test]
    fn event_names_travel_with_their_data() {
        let events = collect("event: content_block_delta\ndata: {\"x\":1}\n\nevent: message_stop\ndata: {}\n\n");
        assert_eq!(events[0].event_name, "content_block_delta");
        assert_eq!(events[0].data, "{\"x\":1}");
        assert_eq!(events[1].event_name, "message_stop");
    }

    #[test]
    fn a_name_without_data_is_not_an_event() {
        assert!(collect("event: ping\n\n").is_empty());
        // 下一个事件的名字不沿用上一个空事件的名字。
        let events = collect("event: a\n\nevent: b\ndata: x\n\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event_name, "b");
    }

    #[test]
    fn crlf_line_endings_and_other_fields_are_handled() {
        let events = collect(": keep-alive\r\nevent: message\r\nid: 7\r\ndata: hello\r\n\r\ndata: bye\r\n\r\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event_name, "message");
        assert_eq!(events[0].data, "hello");
        assert_eq!(events[1].data, "bye");
    }

    #[test]
    fn a_data_line_without_a_space_after_the_colon_keeps_its_content() {
        assert_eq!(collect("data:x\n\n")[0].data, "x");
    }

    #[test]
    fn a_field_named_like_data_is_not_data() {
        assert!(collect("database: x\n\n").is_empty());
    }

    #[test]
    fn an_empty_stream_has_no_events() {
        assert!(collect("").is_empty());
        assert!(collect("\n\n\n").is_empty());
    }

    #[test]
    fn reading_stops_when_cancelled() {
        let cancel = AtomicBool::new(true);
        let result = events("data: x\n\n".as_bytes(), &cancel, |_| Ok(()));
        assert!(matches!(result, Err(Error::Cancelled)));
    }

    #[test]
    fn invalid_utf8_is_a_parse_error() {
        let result = events([0xff, 0xfe, b'\n'].as_slice(), &AtomicBool::new(false), |_| Ok(()));
        assert!(matches!(result, Err(Error::Parse(_))));
    }

    #[test]
    fn json_data_skips_done_markers_and_empty_lines() {
        assert_eq!(json_data("[DONE]").unwrap(), None);
        assert_eq!(json_data("  ").unwrap(), None);
        assert_eq!(json_data(" {\"a\":1} ").unwrap(), Some(serde_json::json!({ "a": 1 })));
        assert!(json_data("{oops").is_err());
    }

    #[test]
    fn truncate_counts_characters_not_bytes() {
        assert_eq!(truncate("你好世界", 4), "你好世界");
        assert_eq!(truncate("你好世界", 2), "你好…");
    }

    #[test]
    fn line_reader_yields_lines_until_eof() {
        let mut reader = LineReader::new("a\nb\r\n\n".as_bytes());
        assert_eq!(reader.next_line().unwrap().as_deref(), Some("a"));
        assert_eq!(reader.next_line().unwrap().as_deref(), Some("b"));
        assert_eq!(reader.next_line().unwrap().as_deref(), Some(""));
        assert_eq!(reader.next_line().unwrap(), None);
    }
}
