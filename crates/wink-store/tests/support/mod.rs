//! 存储层测试的公共装置：每个测试一个独立的存储目录。
//!
//! 用完先关闭数据库再删目录（Windows 上打开的文件删不掉）。

#![allow(dead_code)]

use std::path::PathBuf;

use wink_store::{Paths, Store, WorkDb};

/// 一个临时存储目录，用完自动清理。
pub struct TempStore {
    store: Option<Store>,
    root: PathBuf,
}

impl TempStore {
    /// 以 `label` 命名这个临时目录。
    pub fn new(label: &str) -> TempStore {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-store-{label}-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        TempStore {
            store: Some(store),
            root,
        }
    }

    /// 目录根。
    pub fn root(&self) -> &PathBuf {
        &self.root
    }
}

impl std::ops::Deref for TempStore {
    type Target = Store;

    fn deref(&self) -> &Store {
        self.store.as_ref().expect("全局库已关闭")
    }
}

impl Drop for TempStore {
    fn drop(&mut self) {
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// 一个临时作品库：用完先关库再删目录。
pub struct TempWork {
    store: Option<Store>,
    db: Option<WorkDb>,
    root: PathBuf,
}

impl TempWork {
    /// 新建一个作品并打开它的库。
    pub fn new(label: &str) -> TempWork {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("wink-work-{label}-{}-{serial}", std::process::id()));
        let store = Store::open(Paths::new(&root)).unwrap();
        let work = store.create_work("测试", "").unwrap();
        let db = store.open_work(work.id).unwrap();
        TempWork {
            store: Some(store),
            db: Some(db),
            root,
        }
    }
}

impl std::ops::Deref for TempWork {
    type Target = WorkDb;

    fn deref(&self) -> &WorkDb {
        self.db.as_ref().expect("作品库已关闭")
    }
}

impl Drop for TempWork {
    fn drop(&mut self) {
        self.db = None;
        self.store = None;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
