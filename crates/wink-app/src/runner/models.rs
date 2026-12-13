//! 拉取供应商的模型列表。

use wink_core::Id;
use wink_store::Store;

use super::{JobResult, JobResultOf, deliver};

/// 拉取供应商的模型列表，结果通过 [`JobResult::Models`] 送回。
pub(super) fn fetch_models(store: &Store, provider_id: Id) -> JobResultOf<()> {
    let result = match store.provider(provider_id)? {
        Some(provider) => {
            let endpoint = wink_ai::Endpoint::new(
                provider.provider_protocol,
                provider.provider_base_url,
                provider.provider_api_key,
            );
            wink_ai::Client::new()
                .models(&endpoint)
                .map_err(|error| error.to_string())
        }
        None => Err(format!("供应商 {provider_id} 不存在")),
    };
    let (names, error) = match result {
        Ok(names) => (names, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    deliver(JobResult::Models {
        provider: provider_id,
        names,
        error,
    });
    Ok(())
}
