//! 网页抓取工具：抓取一个网页并返回纯文本。

use serde_json::{Value, json};

use super::args::{display_text, str_arg};
use super::{Effect, ToolContext, ToolDef, ToolError, ToolResult, tool};

/// 网页相关的工具定义。
pub(crate) fn defs() -> Vec<ToolDef> {
    vec![tool(
        "web_fetch",
        "抓取一个网页并返回纯文本，用于查资料、核对设定。只支持 http(s)。",
        Effect::Read,
        &["page_url"],
        json!({ "page_url": { "type": "string", "description": "完整地址" } }),
        |args| format!("抓取网页 {}", display_text(args, "page_url")),
    )]
}

/// 抓取网页并转成纯文本，需先允许联网。
pub(crate) fn web_fetch(args: &Value, ctx: &ToolContext<'_>) -> ToolResult<Value> {
    if !ctx.allow_web {
        return Err(ToolError::Denied);
    }
    let page_url = str_arg(args, "page_url")?.trim();
    if !(page_url.starts_with("http://") || page_url.starts_with("https://")) {
        return Err(ToolError::Invalid("只支持 http(s) 地址".to_owned()));
    }
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(std::time::Duration::from_secs(15)))
        .timeout_recv_body(Some(std::time::Duration::from_secs(30)))
        .http_status_as_error(false)
        .user_agent(concat!("wink/", env!("CARGO_PKG_VERSION")))
        .build();
    let mut response = ureq::Agent::new_with_config(agent)
        .get(page_url)
        .call()
        .map_err(|error| ToolError::Io(format!("抓取 {page_url} 失败：{error}")))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .lossy_utf8(true)
        .read_to_string()
        .map_err(|error| ToolError::Io(format!("读取 {page_url} 失败：{error}")))?;
    if !(200..300).contains(&status) {
        return Err(ToolError::Io(format!("{page_url} 返回 {status}")));
    }
    let page_text = html_to_text(&body);
    let total = page_text.chars().count();
    let excerpt: String = page_text.chars().take(20_000).collect();
    Ok(
        json!({ "page_url": page_url, "status": status, "total_chars": total, "truncated": total > 20_000, "page_text": excerpt }),
    )
}

/// 把 HTML 粗略地转成纯文本：去掉脚本、样式、注释与标签，合并空白。
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            rest = "";
            break;
        };
        let tag = after[1..end].to_ascii_lowercase();
        let skip_content = tag.starts_with("script") || tag.starts_with("style") || tag.starts_with("!--");
        let mut tail = &after[end + 1..];
        if skip_content {
            let close = if tag.starts_with("script") {
                "</script"
            } else if tag.starts_with("style") {
                "</style"
            } else {
                "-->"
            };
            if let Some(close_at) = tail.to_ascii_lowercase().find(close) {
                tail = &tail[close_at..];
            }
        }
        if tag.starts_with('p')
            || tag.starts_with("br")
            || tag.starts_with("div")
            || tag.starts_with("li")
            || tag.starts_with('h')
        {
            out.push('\n');
        } else {
            out.push(' ');
        }
        rest = tail;
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
