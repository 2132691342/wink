//! 选中文字的快捷动作：扩写、润色、续写与消痕。

use std::sync::atomic::AtomicBool;

use wink_agent::actions::{self, ActionInput, ActionKind, Strength};
use wink_core::Id;
use wink_store::Store;

use super::{JobResult, JobResultOf, deliver, gateway, model_of};

#[allow(clippy::too_many_arguments)]
/// 执行选中文字的快捷动作。
pub(super) fn action(
    store: &Store,
    work_id: Id,
    chapter: Id,
    kind: ActionKind,
    input: &ActionInput,
    model_id: Id,
    strength: Strength,
    cancel: &AtomicBool,
) -> JobResultOf<()> {
    let db = store.open_work(work_id)?;
    let model = model_of(store, model_id)?;
    let gateway = gateway(store, model_id)?;
    let mut input = input.clone();
    input.work_rules = db
        .rules()?
        .into_iter()
        .filter(|rule| rule.is_enabled)
        .map(|rule| format!("- {}：{}", rule.rule_name, rule.rule_content))
        .collect::<Vec<_>>()
        .join("\n");
    let original = input.selected_text.clone();
    let (text, traces) = if kind == ActionKind::Humanize {
        let result = actions::humanize(
            &original,
            strength,
            &input,
            &gateway,
            &model.model_name,
            Some(0.7),
            cancel,
            &mut |_| {},
        )?;
        (
            result.humanized_text,
            Some((result.scan_before.traces.len(), result.scan_after.traces.len())),
        )
    } else {
        let text = actions::run(
            kind,
            &input,
            &gateway,
            &model.model_name,
            Some(0.8),
            cancel,
            &mut |_| {},
        )?;
        (text, None)
    };
    deliver(JobResult::Action {
        chapter,
        kind,
        original,
        text,
        traces,
    });
    Ok(())
}
