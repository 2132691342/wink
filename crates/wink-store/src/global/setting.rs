//! 设置项与应用状态。

use rusqlite::{OptionalExtension, params};

use super::Store;
use crate::Result;

impl Store {
    /// 读取设置项；不存在时返回 `None`。
    /// # Errors
    /// 数据库错误。
    pub fn setting(&self, setting_key: &str) -> Result<Option<String>> {
        let setting_value = self
            .connection
            .query_row(
                "SELECT setting_value FROM settings WHERE setting_key = ?1",
                params![setting_key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(setting_value)
    }

    /// 写入设置项。
    /// # Errors
    /// 数据库错误。
    pub fn set_setting(&self, setting_key: &str, setting_value: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO settings (setting_key, setting_value) VALUES (?1, ?2)
             ON CONFLICT (setting_key) DO UPDATE SET setting_value = excluded.setting_value",
            params![setting_key, setting_value],
        )?;
        Ok(())
    }

    /// 读取应用状态（上次打开的作品、窗口大小等）。
    /// # Errors
    /// 数据库错误。
    pub fn state(&self, state_key: &str) -> Result<Option<String>> {
        let state_value = self
            .connection
            .query_row(
                "SELECT state_value FROM app_state WHERE state_key = ?1",
                params![state_key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(state_value)
    }

    /// 写入应用状态。
    /// # Errors
    /// 数据库错误。
    pub fn set_state(&self, state_key: &str, state_value: &str) -> Result<()> {
        self.connection.execute(
            "INSERT INTO app_state (state_key, state_value) VALUES (?1, ?2)
             ON CONFLICT (state_key) DO UPDATE SET state_value = excluded.state_value",
            params![state_key, state_value],
        )?;
        Ok(())
    }
}
