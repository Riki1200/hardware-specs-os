use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard};

static NEXT: AtomicUsize = AtomicUsize::new(0);
static LANGUAGE: Mutex<()> = Mutex::new(());

pub fn language_lock() -> MutexGuard<'static, ()> {
    LANGUAGE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct TempDir {
    root: PathBuf,
}

impl TempDir {
    pub fn new() -> TempDir {
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("hardware-specs-os-test-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create temporary directory");
        TempDir { root }
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn join(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    pub fn dir(&self, relative: &str) -> PathBuf {
        let path = self.join(relative);
        fs::create_dir_all(&path).expect("create directory");
        path
    }

    pub fn file(&self, relative: &str, contents: impl AsRef<[u8]>) -> &TempDir {
        let path = self.join(relative);
        fs::create_dir_all(path.parent().expect("parent directory")).expect("create parent directory");
        fs::write(path, contents).expect("write file");
        self
    }

    pub fn files(&self, relative: &str, entries: &[(&str, &str)]) -> &TempDir {
        for (name, contents) in entries {
            self.file(&format!("{relative}/{name}"), contents);
        }
        self
    }

    pub fn link(&self, relative: &str, target: &str) -> &TempDir {
        let path = self.join(relative);
        fs::create_dir_all(path.parent().expect("parent directory")).expect("create parent directory");
        std::os::unix::fs::symlink(target, path).expect("create symlink");
        self
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
