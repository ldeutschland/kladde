use super::{ENABLED_MARK, ENABLED_STATE, keep_enabled};
use kladde_store::Store;
use std::path::PathBuf;
use uuid::Uuid;

const STORE_KEY: [u8; 32] = [8; 32];

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kladde-finder-{}", Uuid::new_v4()));

        std::fs::create_dir_all(&dir).unwrap();

        Self(dir)
    }

    fn store(&self, name: &str) -> Store {
        Store::open(&self.0.join(name), &STORE_KEY).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn restoring_a_snapshot_keeps_the_finder_as_it_is_now() {
    let scratch = Scratch::new();
    let (live, staged) = (scratch.store("live.db"), scratch.store("staged.db"));

    live.set_state(ENABLED_STATE, ENABLED_MARK).unwrap();
    keep_enabled(&live, &staged).unwrap();
    assert!(staged.has_state(ENABLED_STATE).unwrap());

    live.clear_state(ENABLED_STATE).unwrap();
    keep_enabled(&live, &staged).unwrap();
    assert!(!staged.has_state(ENABLED_STATE).unwrap());
}
