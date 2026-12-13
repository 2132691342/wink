//! wink 的 BYOK 模型网关。
//!
//! 每个供应商一个协议适配器（[`openai`]、[`anthropic`]、[`gemini`]、[`responses`]），把 [`wink_core::chat`] 里的请求、流式事件与工具调用翻译成各家协议；[`Client`] 是统一的入口，按供应商的协议发出请求，读取 SSE 流，边读边把增量交给回调。这里不做任何中转、不存密钥之外的任何东西：密钥由用户填写，随请求发往用户自己配置的地址。

mod anthropic;
mod client;
mod gemini;
mod openai;
mod responses;
mod sse;

pub use client::{Client, Collector, Endpoint};

use std::fmt;

/// 网关层的错误。
#[derive(Debug)]
pub enum Error {
    /// 网络或 HTTP 层的错误。
    Http(String),
    /// 供应商返回的错误。
    Status {
        /// HTTP 状态码。
        status: u16,
        /// 响应正文（已截短）。
        body: String,
    },
    /// 响应无法解析。
    Parse(String),
    /// 流式响应中途报告的错误。
    Stream(String),
    /// 请求被取消。
    Cancelled,
    /// 配置有误（地址为空、缺少密钥等）。
    Config(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Http(reason) => write!(f, "网络错误：{reason}"),
            Error::Status { status, body } => write!(f, "供应商返回 {status}：{}", body.trim()),
            Error::Parse(reason) => write!(f, "响应无法解析：{reason}"),
            Error::Stream(reason) => write!(f, "流中错误：{reason}"),
            Error::Cancelled => write!(f, "已取消"),
            Error::Config(reason) => write!(f, "配置有误：{reason}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<wink_core::Error> for Error {
    fn from(error: wink_core::Error) -> Error {
        match error {
            wink_core::Error::Cancelled => Error::Cancelled,
            other => Error::Parse(other.to_string()),
        }
    }
}

impl From<Error> for wink_core::Error {
    fn from(error: Error) -> wink_core::Error {
        match error {
            Error::Cancelled => wink_core::Error::Cancelled,
            other => wink_core::Error::Provider(other.to_string()),
        }
    }
}

/// 一个可直接对话的模型：客户端加上连接目标；实现 [`wink_core::chat::ChatModel`]。
#[derive(Debug, Clone)]
pub struct Gateway {
    client: Client,
    endpoint: Endpoint,
}

impl Gateway {
    /// 以默认客户端构造。
    pub fn new(endpoint: Endpoint) -> Gateway {
        Gateway {
            client: Client::new(),
            endpoint,
        }
    }

    /// 以指定的客户端构造。
    pub fn with_client(client: Client, endpoint: Endpoint) -> Gateway {
        Gateway { client, endpoint }
    }

    /// 连接目标。
    pub fn endpoint(&self) -> &Endpoint {
        &self.endpoint
    }

    /// 发一次非流式请求。
    /// # Errors
    /// 见 [`Client::complete`]。
    pub fn complete(&self, request: &wink_core::chat::ChatRequest) -> Result<wink_core::chat::ChatResult> {
        self.client.complete(&self.endpoint, request)
    }
}

impl wink_core::chat::ChatModel for Gateway {
    fn stream(
        &self,
        request: &wink_core::chat::ChatRequest,
        cancel: &std::sync::atomic::AtomicBool,
        sink: &mut dyn FnMut(wink_core::chat::StreamEvent),
    ) -> wink_core::Result<wink_core::chat::ChatResult> {
        Ok(self.client.chat(&self.endpoint, request, cancel, sink)?)
    }

    fn list_models(&self) -> wink_core::Result<Vec<String>> {
        Ok(self.client.models(&self.endpoint)?)
    }
}

/// 网关层的 `Result`，错误类型默认是 [`Error`]。
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// 把 `base_url` 和 `path` 拼成一个地址：`base_url` 末尾的 `/` 去掉，`path` 以 `/` 开头。
pub fn join_url(base_url: &str, path: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

/// 供应商地址里是否已经写了具体的端点（用户把 `/chat/completions` 之类填进了 Base URL）。
pub fn has_endpoint(base_url: &str) -> bool {
    let path = base_url.trim().trim_end_matches('/');
    path.rsplit('/').next().is_some_and(|last| {
        last.contains("completions") || last.contains("messages") || last.contains("responses") || last == "models"
    })
}

/// 去掉 Base URL 末尾的具体端点（`/chat/completions`、`/responses`、`/messages`、`/models`），得到接口根地址；没有端点时原样返回。
pub fn strip_endpoint(base_url: &str) -> &str {
    let base = base_url.trim().trim_end_matches('/');
    for suffix in ["/chat/completions", "/responses", "/messages", "/models"] {
        if let Some(root) = base.strip_suffix(suffix) {
            return root;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_stripped_from_the_base_url() {
        assert_eq!(strip_endpoint("https://x.cn/v1/chat/completions"), "https://x.cn/v1");
        assert_eq!(strip_endpoint("https://x.cn/v1/responses/"), "https://x.cn/v1");
        assert_eq!(strip_endpoint("https://x.cn/v1/messages"), "https://x.cn/v1");
        assert_eq!(strip_endpoint("https://x.cn/v1/models"), "https://x.cn/v1");
        assert_eq!(strip_endpoint("https://x.cn/v1"), "https://x.cn/v1");
        assert_eq!(strip_endpoint("https://x.cn/v1/chat"), "https://x.cn/v1/chat");
    }

    #[test]
    fn urls_join_without_double_slashes() {
        assert_eq!(
            join_url("https://api.openai.com/v1/", "/chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(
            join_url("https://api.openai.com/v1", "chat/completions"),
            "https://api.openai.com/v1/chat/completions"
        );
        assert_eq!(join_url(" https://x.cn/v1 ", "/models"), "https://x.cn/v1/models");
    }

    #[test]
    fn a_base_url_with_an_endpoint_is_detected() {
        assert!(has_endpoint("https://api.deepseek.com/v1/chat/completions"));
        assert!(has_endpoint("https://api.anthropic.com/v1/messages/"));
        assert!(has_endpoint("https://x.cn/v1/responses"));
        assert!(!has_endpoint("https://api.openai.com/v1"));
        assert!(!has_endpoint("https://generativelanguage.googleapis.com/v1beta"));
    }

    #[test]
    fn errors_read_as_sentences() {
        assert_eq!(Error::Cancelled.to_string(), "已取消");
        assert_eq!(
            Error::Status {
                status: 401,
                body: " invalid key \n".to_owned()
            }
            .to_string(),
            "供应商返回 401：invalid key"
        );
        assert_eq!(
            Error::Stream("overloaded".to_owned()).to_string(),
            "流中错误：overloaded"
        );
    }
}
