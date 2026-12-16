//! 自动化工作流：在后台线程上跑完一条工作流，把进度与最终结果送回界面。

use std::sync::atomic::AtomicBool;

use wink_agent::workflow::{WorkflowEvent, WorkflowOutcome};
use wink_core::Id;
use wink_store::Store;

use super::{JobError, JobResult, JobResultOf, deliver};

/// 跑一条自动化工作流。
pub(super) fn run_workflow(
    store: &Store,
    work_id: Id,
    workflow_id: Id,
    model_id: Id,
    cancel: &AtomicBool,
) -> JobResultOf<()> {
    if store.model(model_id)?.is_none() {
        return Err(JobError::NotFound(format!("模型 {model_id}")));
    }
    let outcome: WorkflowOutcome =
        wink_agent::workflow::run(store, work_id, workflow_id, model_id, cancel, &mut |event| {
            if let WorkflowEvent::Progress { done, total, step_text } = event {
                deliver(JobResult::WorkflowProgress {
                    workflow: workflow_id,
                    done,
                    total,
                    step_text,
                });
            }
        })?;
    deliver(JobResult::WorkflowDone {
        workflow: workflow_id,
        run_status: outcome.run_status,
        run_summary: outcome.run_summary,
        chapters_written: outcome.chapters_written,
    });
    Ok(())
}
