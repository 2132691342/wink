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
    pub event_data: String,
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
            return Ok(data.map(|data| SseEvent {
                event_name,
                event_data: data,
            }));
        };
        match parse_line(&line) {
            Line::Boundary => {
                if let Some(data) = data.take() {
                    return Ok(Some(SseEvent {
                        event_name,
                        event_data: data,
                    }));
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
