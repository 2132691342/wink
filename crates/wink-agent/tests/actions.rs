//! 快捷动作与消痕：改写选中文字，以及本地扫描出的「AI 痕迹」。

use std::sync::atomic::AtomicBool;

use wink_agent::actions::{ActionInput, ActionKind, Strength, TraceKind, humanize, run, scan};
use wink_core::chat::{ChatMessage, ChatResult, StreamEvent};

/// 按剧本回复的模型。
fn saying(text: &str) -> impl wink_core::chat::ChatModel {
    struct Saying(String);
    impl wink_core::chat::ChatModel for Saying {
        fn stream(
            &self,
            _request: &wink_core::chat::ChatRequest,
            _cancel: &AtomicBool,
            _sink: &mut dyn FnMut(StreamEvent),
        ) -> wink_core::Result<ChatResult> {
            Ok(ChatResult {
                reply_message: ChatMessage::assistant(&self.0),
                token_usage: None,
            })
        }
        fn list_models(&self) -> wink_core::Result<Vec<String>> {
            Ok(Vec::new())
        }
    }
    Saying(text.to_owned())
}

/// 动作的输入。
fn input() -> ActionInput {
    ActionInput {
        selected_text: "他站起来，走到门口，推开门。".to_owned(),
        context_before: "上文".to_owned(),
        context_after: "下文".to_owned(),
        action_instruction: "改得更自然".to_owned(),
        work_rules: String::new(),
    }
}

/// 每个动作有自己的名字与说明。
#[test]
fn action_labels_round_trip() {
    for kind in [
        ActionKind::Expand,
        ActionKind::Polish,
        ActionKind::Continue,
        ActionKind::Humanize,
    ] {
        assert_eq!(ActionKind::from_label(kind.label()), Some(kind));
    }
    for strength in [
        Strength::Minimal,
        Strength::Light,
        Strength::Medium,
        Strength::Strong,
        Strength::Aggressive,
    ] {
        assert_eq!(Strength::from_label(strength.label()), Some(strength));
        assert!(!strength.guidance().is_empty());
    }
}

/// 每个动作的系统提示都带共享规则和自己的指令。
#[test]
fn every_action_has_its_own_instructions_and_the_shared_rules() {
    let mut prompts = Vec::new();
    for kind in [
        ActionKind::Expand,
        ActionKind::Polish,
        ActionKind::Continue,
        ActionKind::Humanize,
    ] {
        let prompt = wink_agent::actions::system_prompt(kind, &input());
        assert!(prompt.contains("# 核心规则"), "{kind:?} 缺共享规则");
        prompts.push(prompt);
    }
    // 每个动作的提示各不相同。
    for (i, first) in prompts.iter().enumerate() {
        for second in prompts.iter().skip(i + 1) {
            assert_ne!(first, second);
        }
    }

    // 作品规则带进来。
    let mut with_rules = input();
    with_rules.work_rules = "不写破折号".to_owned();
    let prompt = wink_agent::actions::system_prompt(ActionKind::Polish, &with_rules);
    assert!(prompt.contains("不写破折号"));
}

/// 用户消息把选中文字与上下文分块标出来；上下文太长时截断。
#[test]
fn the_user_message_frames_the_selection_with_its_context() {
    let message = wink_agent::actions::user_message(ActionKind::Polish, &input());
    assert!(message.contains("【上文】"));
    assert!(message.contains("【选中】"));
    assert!(message.contains("【下文】"));
    assert!(message.contains("【要求】"));
    assert!(message.contains("他站起来，走到门口，推开门。"));

    // 上文留尾部，下文留头部。
    let mut long = input();
    long.context_before = "甲".repeat(3000);
    long.context_after = "乙".repeat(3000);
    let message = wink_agent::actions::user_message(ActionKind::Polish, &long);
    // 上文截到 1200 字，下文截到 800 字。
    assert!(
        message.chars().count() < 2200,
        "上下文没有截断：{}",
        message.chars().count()
    );
    // 续写不需要选中的文字。
    let message = wink_agent::actions::user_message(ActionKind::Continue, &input());
    assert!(!message.contains("【选中】"));
}

/// 动作调一次模型并把结果返回。
#[test]
fn an_action_calls_the_model_once_and_returns_its_text() {
    let model = saying("改好了。");
    let text = run(
        ActionKind::Polish,
        &input(),
        &model,
        "test-model",
        Some(0.8),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(text, "改好了。");
}

/// 没有选中文字时，续写之外的动作直接拒绝。
#[test]
fn an_action_without_a_selection_is_refused_unless_it_continues() {
    let mut empty = input();
    empty.selected_text = "   ".to_owned();
    let model = saying("改好了。");
    let result = run(
        ActionKind::Polish,
        &empty,
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    );
    assert!(result.is_err());

    let text = run(
        ActionKind::Continue,
        &empty,
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(text, "改好了。");
}

/// 本地扫描能认出每一类痕迹。
///
/// 句子按句末标点切分，所以每一类痕迹都要放在自己那句话里。
#[test]
fn the_scan_finds_each_kind_of_trace() {
    let long = "这".repeat(80);
    let text = format!(
        "他站了起来——然后笑了。\n与此同时，事情变得复杂起来。\n她的眼神中闪过一丝犹豫。\n值得一提的是，这一夜很长。\n{long}。"
    );
    let result = scan(&text);
    let kinds: Vec<TraceKind> = result.by_kind().into_iter().map(|(kind, _)| kind).collect();
    assert!(kinds.contains(&TraceKind::Dash), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::Connector), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::Cliché), "{kinds:?}");
    assert!(kinds.contains(&TraceKind::LongSentence), "{kinds:?}");
    assert!(result.density() > 0);
}

/// 干净的文字扫不出痕迹。
#[test]
fn a_clean_text_has_no_traces() {
    let result = scan("他推开门，走进夜里。雨落在瓦片上，一声接一声。");
    assert!(result.traces.is_empty(), "{:?}", result.traces);
}

/// 一句长句只记一次，不按标点拆开重复记。
#[test]
fn long_sentences_are_flagged_once_per_sentence() {
    let long = "这".repeat(80);
    let result = scan(&format!("{long}。"));
    let count = result
        .by_kind()
        .into_iter()
        .find(|(kind, _)| *kind == TraceKind::LongSentence)
        .map(|(_, count)| count)
        .unwrap_or(0);
    assert_eq!(count, 1);
}

/// 三段式：恰好三个短分句，长度相近，而且三个分句共用同一个句式骨架字。
#[test]
fn triads_need_three_similar_parts() {
    // 三个长度接近的分句，共用骨架字「很」。
    let triad = "他很冷，他很累，他很怕";
    let result = scan(triad);
    assert!(
        result
            .by_kind()
            .into_iter()
            .any(|(kind, count)| kind == TraceKind::Triad && count > 0),
        "{:?}",
        result.traces
    );

    // 只是三个短句、没有共同骨架的，不算。
    let plain = "他站起来，走到门口，推开门";
    assert!(
        !scan(plain)
            .by_kind()
            .into_iter()
            .any(|(kind, count)| kind == TraceKind::Triad && count > 0)
    );

    // 只有两个分句，也不算。
    let pair = "他很冷，他很累";
    assert!(
        !scan(pair)
            .by_kind()
            .into_iter()
            .any(|(kind, count)| kind == TraceKind::Triad && count > 0)
    );

    // 长度差太多，也不算。
    let uneven = "他很冷，他很累，他在这里站了很久很久很久";
    assert!(
        !scan(uneven)
            .by_kind()
            .into_iter()
            .any(|(kind, count)| kind == TraceKind::Triad && count > 0)
    );
}

/// 消痕：先扫描，再把命中的句子交给模型改写，最后再扫一次验收。
#[test]
fn humanize_passes_the_traces_and_the_strength_to_the_model() {
    let model = saying("他站了起来，走了出去。");
    let result = humanize(
        "他站了起来——然后走了出去。",
        Strength::Strong,
        &input(),
        &model,
        "test-model",
        Some(0.7),
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.humanized_text, "他站了起来，走了出去。");
    assert!(result.scan_before.traces.len() >= result.scan_after.traces.len());
}

/// 干净的文本只让模型轻微顺句。
#[test]
fn humanizing_clean_text_tells_the_model_to_go_light() {
    let model = saying("他推开门，走进夜里。");
    let result = humanize(
        "他推开门，走进夜里。",
        Strength::Light,
        &input(),
        &model,
        "test-model",
        None,
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    assert!(result.scan_before.traces.is_empty());
    assert_eq!(result.scan_after.traces.len(), 0);
}
