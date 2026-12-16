//! 记忆：从会话里提取，以及整理全部作品的记忆。

use std::sync::atomic::AtomicBool;

use wink_core::Id;
use wink_store::Store;

use super::{JobResult, JobResultOf, deliver, gateway, history, model_of};

/// 从会话提取记忆。
pub(super) fn extract_memory(
    store: &Store,
    work_id: Id,
    session: Id,
    model_id: Id,
    cancel: &AtomicBool,
) -> JobResultOf<()> {
    let db = store.open_work(work_id)?;
    let model = model_of(store, model_id)?;
    let gateway = gateway(store, model_id)?;
    let past = history(&db.messages(session)?);
    let stored = wink_agent::memory::extract(&db, &past, &gateway, &model.model_name, Some(session), cancel, |_| {})?;
    deliver(JobResult::Memory { stored });
    Ok(())
}

/// 整理全部作品的记忆。
pub(super) fn dream(store: &Store, model_id: Id, cancel: &AtomicBool) -> JobResultOf<()> {
    let model_id = store
        .resolve_slot(wink_core::ai::Slot::Dream)?
        .map_or(model_id, |model| model.id);
    let model = model_of(store, model_id)?;
    let gateway = gateway(store, model_id)?;
    let mut total = (0, 0, 0, 0);
    for work in store.works()? {
        let db = store.open_work(work.id)?;
        let report = wink_agent::memory::dream(&db, &gateway, &model.model_name, cancel)?;
        total.0 += report.memory_added;
        total.1 += report.memory_merged;
        total.2 += report.memory_updated;
        total.3 += report.memory_removed;
    }
    deliver(JobResult::Dreamed {
        added: total.0,
        merged: total.1,
        updated: total.2,
        removed: total.3,
    });
    Ok(())
}
