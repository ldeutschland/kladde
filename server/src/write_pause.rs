use crate::{Fault, Result};
use axum::http::StatusCode;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use uuid::Uuid;

const PAUSE: Duration = Duration::from_secs(180);

#[derive(Default)]
pub struct WritePauses(Mutex<HashMap<Uuid, Instant>>);

impl WritePauses {
    pub fn begin(&self, account: Uuid) {
        if let Ok(mut paused) = self.0.lock() {
            paused.retain(|_, since| since.elapsed() < PAUSE);
            paused.insert(account, Instant::now());
        }
    }

    pub fn end(&self, account: Uuid) {
        if let Ok(mut paused) = self.0.lock() {
            paused.remove(&account);
        }
    }

    pub fn check(&self, account: Uuid) -> Result<()> {
        let allowed = self.0.lock().is_ok_and(|paused| {
            paused
                .get(&account)
                .is_none_or(|since| since.elapsed() >= PAUSE)
        });

        if !allowed {
            return Err(Fault(StatusCode::SERVICE_UNAVAILABLE));
        }

        Ok(())
    }
}
