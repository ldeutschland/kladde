use std::{
    fs,
    path::{Path, PathBuf},
};

use uuid::Uuid;

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-parts-{}", Uuid::new_v4()));

        fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
