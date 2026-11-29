mod chunks;
pub mod controls;
mod engine;
mod indexer;
pub mod search;

pub use controls::forget;

#[cfg(target_os = "ios")]
pub use controls::{come_back, leave};
pub use indexer::{index, wake};

const INDEX_KEY: &str = "embeddinggemma-2-270m/3";
