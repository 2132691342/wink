//! 用量记录与汇总。

use rusqlite::params;
use wink_core::ai::{Feature, UsageRecord};
use wink_core::chat::Usage;

use super::Store;
use crate::{Result, enum_text};

/// 一段时间内的用量汇总。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageSummary {
    /// 请求数。
    pub usage_requests: i64,
    /// 总用量。
    pub usage_total: Usage,
    /// 按功能分组的（功能、请求数、用量）。
    pub usage_by_feature: Vec<(Feature, i64, Usage)>,
}

impl Store {
    /// 记录一次模型调用。
    /// # Errors
    /// 数据库错误。
    pub fn record_usage(&self, record: &UsageRecord) -> Result<()> {
        self.connection.execute(
            "INSERT INTO usage_records (work_id, session_id, provider_id, model_id, usage_feature, input_tokens,
                    output_tokens, cache_read_tokens, cache_write_tokens, reasoning_tokens, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                record.work_id,
                record.session_id,
                record.provider_id,
                record.model_id,
                enum_text(&record.usage_feature),
                record.token_usage.input_tokens,
                record.token_usage.output_tokens,
                record.token_usage.cache_read_tokens,
                record.token_usage.cache_write_tokens,
                record.token_usage.reasoning_tokens,
                record.created_at,
            ],
        )?;
        Ok(())
    }

    /// `since`（Unix 毫秒，含）之后的用量汇总：总用量、请求数，以及按功能分组的用量。
    /// # Errors
    /// 数据库错误。
    pub fn usage_since(&self, since: i64) -> Result<UsageSummary> {
        let mut statement = self.connection.prepare(
            "SELECT usage_feature, COUNT(*), SUM(input_tokens), SUM(output_tokens), SUM(cache_read_tokens),
                    SUM(cache_write_tokens), SUM(reasoning_tokens)
             FROM usage_records WHERE created_at >= ?1 GROUP BY usage_feature",
        )?;
        let rows = statement
            .query_map(params![since], |row| {
                let feature_text: String = row.get(0)?;
                Ok((
                    feature_text,
                    row.get::<_, i64>(1)?,
                    Usage {
                        input_tokens: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                        output_tokens: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        cache_read_tokens: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        cache_write_tokens: row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        reasoning_tokens: row.get::<_, Option<i64>>(6)?.unwrap_or(0),
                    },
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut summary = UsageSummary::default();
        for (feature_text, requests, usage) in rows {
            summary.usage_requests += requests;
            summary.usage_total.add(&usage);
            if let Some(usage_feature) = Feature::ALL.into_iter().find(|item| enum_text(item) == feature_text) {
                summary.usage_by_feature.push((usage_feature, requests, usage));
            }
        }
        Ok(summary)
    }
}
