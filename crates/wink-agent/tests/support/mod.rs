//! 智能体层测试的公共装置：一个按剧本回复的假模型，与一个临时作品库。

#![allow(dead_code)]

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

use wink_core::chat::{ChatMessage, ChatRequest, ChatResult, ChatRole, StreamEvent, ToolCall, Usage};
use wink_core::model::ChapterKind;
use wink_store::{Paths, Store, WorkDb};

/// 按剧本依次回复的假模型。
///
/// 剧本里每一条是一次模型调用的完整回复：可以带工具调用，也可以只是一段话。
/// 记录下收到的请求，用来检查工具白名单与系统提示。
pub struct Scripted {
    replies: Mutex<VecDeque<ChatResult>>,
    requests: Mutex<Vec<ChatRequest>>,
    fail_after: usize,
}

impl Scripted {
    /// 用 `replies` 作为剧本。
    pub fn new(replies: Vec<ChatResult>) -> Scripted {
        Scripted {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(Vec::new()),
            fail_after: usize::MAX,
        }
    }

    /// 让第 `n` 次之后的调用都失败，用来测供应商故障。
    pub fn failing_after(mut self, n: usize) -> Scripted {
        self.fail_after = n;
        self
    }

    /// 收到的所有请求。
    pub fn requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl wink_core::chat::ChatModel for Scripted {
    fn stream(
        &self,
        request: &ChatRequest,
        cancel: &std::sync::atomic::AtomicBool,
        sink: &mut dyn FnMut(StreamEvent),
    ) -> wink_core::Result<ChatResult> {
        use std::sync::atomic::Ordering;
        if cancel.load(Ordering::Relaxed) {
            return Err(wink_core::Error::Cancelled);
        }
        self.requests.lock().unwrap().push(request.clone());
        if self.requests.lock().unwrap().len() > self.fail_after {
            return Err(wink_core::Error::Provider("模拟的供应商故障".to_owned()));
        }
        let reply = self.replies.lock().unwrap().pop_front().expect("剧本用完了");
        if !reply.reply_message.message_content.is_empty() {
            sink(StreamEvent::Text(reply.reply_message.message_content.clone()));
        }
        for call in &reply.reply_message.tool_calls {
            sink(StreamEvent::ToolCall(call.clone()));
        }
        if let Some(usage) = reply.token_usage {
            sink(StreamEvent::Usage(usage));
        }
        Ok(reply)
    }

    fn list_models(&self) -> wink_core::Result<Vec<String>> {
        Ok(vec!["test-model".to_owned()])
    }
}

/// 一条只有正文的回复。
pub fn reply(content: &str) -> ChatResult {
    ChatResult {
        reply_message: ChatMessage::assistant(content),
        token_usage: None,
    }
}

/// 一条只有工具调用的回复。
pub fn tool_reply(calls: Vec<(&str, &str, &str)>) -> ChatResult {
    ChatResult {
        reply_message: ChatMessage {
            message_role: ChatRole::Assistant,
            message_content: String::new(),
            reasoning_content: None,
            tool_calls: calls
                .into_iter()
                .map(|(call_id, tool_name, tool_arguments)| ToolCall {
                    tool_call_id: call_id.to_owned(),
                    tool_name: tool_name.to_owned(),
                    tool_arguments: tool_arguments.to_owned(),
                })
                .collect(),
            tool_call_id: None,
            tool_name: None,
        },
        token_usage: Some(Usage {
            input_tokens: 10,
            output_tokens: 5,
            ..Usage::default()
        }),
    }
}

/// 一个带作品库的临时目录：测试结束时先关闭两个库再删目录（Windows 上打开的文件删不掉）。
pub struct Fixture {
    pub store: Store,
    pub db: WorkDb,
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    /// 建一个带一卷一章的作品库。
    pub fn new() -> Fixture {
        Fixture::with_chapters(true)
    }

    /// 建一个空的作品库。
    pub fn empty() -> Fixture {
        Fixture::with_chapters(false)
    }

    fn with_chapters(seeded: bool) -> Fixture {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-agent-test-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        if seeded {
            let volume = db.create_chapter(None, ChapterKind::Volume, "第一卷", None).unwrap();
            db.create_chapter(Some(volume.id), ChapterKind::Chapter, "开端", None)
                .unwrap();
        }
        Fixture { store, db, root }
    }
}
