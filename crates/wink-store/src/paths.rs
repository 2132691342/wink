//! 存储目录：全局库与作品库的位置。默认在用户的应用数据目录下（Windows 是 `%APPDATA%\wink`，
//! macOS 是 `~/Library/Application Support/wink`，其他平台是 `~/.local/share/wink`）。
//! 环境变量 `WINK_HOME` 与设置项 `storage.dir` 可以改到别处（后者由调用方读取后传进来）。

use std::path::{Path, PathBuf};

use crate::{Result, open_connection};

/// 存储目录的布局。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    root: PathBuf,
}

impl Paths {
    /// 以 `root` 为根目录。
    pub fn new(root: impl Into<PathBuf>) -> Paths {
        Paths { root: root.into() }
    }

    /// 用户的数据目录：环境变量 `WINK_HOME`，否则是平台的应用数据目录下的 `wink`。
    pub fn default_root() -> PathBuf {
        if let Some(home) = std::env::var_os("WINK_HOME").filter(|home| !home.is_empty()) {
            return PathBuf::from(home);
        }
        platform_data_dir()
            .unwrap_or_else(|| PathBuf::from(".wink"))
            .join("wink")
    }

    /// 根目录。
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// 全局库 `wink.sqlite`。
    pub fn global_db(&self) -> PathBuf {
        self.root.join("wink.sqlite")
    }

    /// 作品库目录 `works/`。
    pub fn works_dir(&self) -> PathBuf {
        self.root.join("works")
    }

    /// 作品 `work_id` 的库 `works/<id>.sqlite`。
    pub fn work_db(&self, work_id: i64) -> PathBuf {
        self.works_dir().join(format!("{work_id}.sqlite"))
    }

    /// 图片等附件目录 `media/`。
    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }

    /// 备份目录 `backups/`。
    pub fn backups_dir(&self) -> PathBuf {
        self.root.join("backups")
    }

    /// 日志目录 `logs/`。
    pub fn logs_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// 创建根目录与各个子目录。
    /// # Errors
    /// 目录无法创建。
    pub fn ensure(&self) -> Result<()> {
        for dir in [
            &self.root,
            &self.works_dir(),
            &self.media_dir(),
            &self.backups_dir(),
            &self.logs_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }

    /// 打开全局库（文件不存在时创建）。
    /// # Errors
    /// 目录或数据库无法创建。
    pub fn open_global(&self) -> Result<rusqlite::Connection> {
        open_connection(&self.global_db())
    }

    /// 打开作品 `work_id` 的库（文件不存在时创建）。
    /// # Errors
    /// 目录或数据库无法创建。
    pub fn open_work(&self, work_id: i64) -> Result<rusqlite::Connection> {
        open_connection(&self.work_db(work_id))
    }
}

/// 平台的应用数据目录，不带应用名。
fn platform_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA")
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(|home| PathBuf::from(home).join("Library/Application Support"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = std::env::var_os("XDG_DATA_HOME").filter(|dir| !dir.is_empty()) {
            return Some(PathBuf::from(dir));
        }
        std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(|home| PathBuf::from(home).join(".local/share"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_is_rooted_at_the_given_directory() {
        let paths = Paths::new("/data/wink");
        assert_eq!(paths.global_db(), PathBuf::from("/data/wink/wink.sqlite"));
        assert_eq!(paths.work_db(7), PathBuf::from("/data/wink/works/7.sqlite"));
        assert_eq!(paths.media_dir(), PathBuf::from("/data/wink/media"));
        assert_eq!(paths.backups_dir(), PathBuf::from("/data/wink/backups"));
        assert_eq!(paths.logs_dir(), PathBuf::from("/data/wink/logs"));
    }

    #[test]
    fn ensure_creates_every_directory() {
        let root = std::env::temp_dir().join(format!("wink-paths-{}", wink_core::now_ms()));
        let paths = Paths::new(&root);
        paths.ensure().unwrap();
        assert!(paths.works_dir().is_dir());
        assert!(paths.media_dir().is_dir());
        assert!(paths.backups_dir().is_dir());
        assert!(paths.logs_dir().is_dir());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
