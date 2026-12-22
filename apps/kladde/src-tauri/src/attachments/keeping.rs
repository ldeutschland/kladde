use super::{
    background_uploads, downloads,
    transfers::{self, Overview},
    uploads::Uploads,
};

use crate::platform::{
    app_lifecycle::{Hold, away},
    continued_processing::ContinuedProcessing,
};

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use tauri::{AppHandle, Manager};

const WORK_NAME: &str = "drive-transfers";
const CHECK_EVERY: Duration = Duration::from_millis(250);
const IDLE_CHECKS: u32 = 20;
const MAX_TITLE_CHARS: usize = 80;
const INVALID_TITLE: &str = "Invalid title";

static KEEPING: AtomicBool = AtomicBool::new(false);

pub(super) fn clean_title(title: &str) -> Option<String> {
    let kept: String = title
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TITLE_CHARS)
        .collect();
    let trimmed = kept.trim();

    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn unfinished(overview: &Overview) -> bool {
    !overview.paused && overview.done < overview.total
}

pub(super) fn moving(overview: &Overview) -> bool {
    unfinished(overview) && overview.problem.is_none()
}

fn hold_back(app: &AppHandle) {
    transfers::hold_back(true);

    if !away() {
        transfers::hold_back(false);

        return;
    }

    downloads::interrupt();
    let _ = app.state::<Uploads>().interrupt();
    let app = app.clone();

    tauri::async_runtime::spawn_blocking(move || background_uploads::hand_off(&app));
}

#[cfg(target_os = "ios")]
pub fn active() -> bool {
    KEEPING.load(Ordering::SeqCst)
}

async fn keep(app: &AppHandle, title: &str) {
    let work = ContinuedProcessing::begin(WORK_NAME, title);
    let _hold = Hold::new();
    let mut idle = 0;

    while idle < IDLE_CHECKS {
        tokio::time::sleep(CHECK_EVERY).await;
        let shown = transfers::overview();

        if !work.progress(shown.done, shown.total) {
            if away() {
                hold_back(app);
            }

            work.finish(false);

            return;
        }

        idle = if moving(&shown) { 0 } else { idle + 1 };
    }

    let stalled = unfinished(&transfers::overview());

    if stalled && away() {
        hold_back(app);
    }

    work.finish(!stalled);
}

#[tauri::command]
pub fn drive_keep_transferring(app: AppHandle, title: String) -> Result<(), String> {
    let title = clean_title(&title).ok_or(INVALID_TITLE)?;

    if KEEPING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }

    tauri::async_runtime::spawn(async move {
        keep(&app, &title).await;
        KEEPING.store(false, Ordering::SeqCst);
    });

    Ok(())
}

#[cfg(test)]
mod tests;
