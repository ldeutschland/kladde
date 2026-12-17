use crate::{App, Shared};
use axum::{
    extract::{MatchedPath, Request, State},
    http::StatusCode,
    middleware::Next,
    response::Response,
};

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use uuid::Uuid;

const REPORT_EVERY: Duration = Duration::from_secs(60);
const FAILURE_LINES_PER_REPORT: u64 = 20;
const UNROUTED: &str = "unrouted";

#[derive(Default)]
pub struct Counts {
    requests: AtomicU64,
    refused: AtomicU64,
    throttled: AtomicU64,
    full: AtomicU64,
    failed: AtomicU64,
    uploaded: AtomicU64,
    downloaded: AtomicU64,
    damaged: AtomicU64,
    unchecked: AtomicU64,
}

#[derive(Debug, PartialEq)]
enum Outcome {
    Served,
    Refused,
    Throttled,
    Full,
    Failed,
}

#[derive(Debug, Default, PartialEq)]
struct Minute {
    requests: u64,
    refused: u64,
    throttled: u64,
    full: u64,
    failed: u64,
    uploaded: u64,
    downloaded: u64,
    damaged: u64,
    unchecked: u64,
}

#[derive(Debug, Default, PartialEq)]
struct Open {
    sockets: u64,
    uploads: u64,
    downloads: u64,
}

fn outcome(status: StatusCode) -> Outcome {
    match status {
        StatusCode::TOO_MANY_REQUESTS => Outcome::Throttled,
        StatusCode::INSUFFICIENT_STORAGE => Outcome::Full,
        status if status.is_server_error() => Outcome::Failed,
        status if status.is_client_error() => Outcome::Refused,
        _ => Outcome::Served,
    }
}

fn taken(count: &AtomicU64) -> u64 {
    count.swap(0, Ordering::Relaxed)
}

impl Counts {
    fn counter(&self, outcome: &Outcome) -> Option<&AtomicU64> {
        match outcome {
            Outcome::Served => None,
            Outcome::Refused => Some(&self.refused),
            Outcome::Throttled => Some(&self.throttled),
            Outcome::Full => Some(&self.full),
            Outcome::Failed => Some(&self.failed),
        }
    }

    fn note(&self, status: StatusCode) -> bool {
        let outcome = outcome(status);

        self.requests.fetch_add(1, Ordering::Relaxed);
        let Some(counter) = self.counter(&outcome) else {
            return false;
        };

        let earlier = counter.fetch_add(1, Ordering::Relaxed);

        outcome == Outcome::Failed && earlier < FAILURE_LINES_PER_REPORT
    }

    pub fn note_upload(&self, bytes: usize) {
        self.uploaded.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub fn note_download(&self, bytes: u64) {
        self.downloaded.fetch_add(bytes, Ordering::Relaxed);
    }

    pub fn note_damaged(&self) {
        self.damaged.fetch_add(1, Ordering::Relaxed);
    }

    pub fn note_unchecked(&self) {
        self.unchecked.fetch_add(1, Ordering::Relaxed);
    }

    fn minute(&self) -> Minute {
        Minute {
            requests: taken(&self.requests),
            refused: taken(&self.refused),
            throttled: taken(&self.throttled),
            full: taken(&self.full),
            failed: taken(&self.failed),
            uploaded: taken(&self.uploaded),
            downloaded: taken(&self.downloaded),
            damaged: taken(&self.damaged),
            unchecked: taken(&self.unchecked),
        }
    }
}

fn running(counts: &Mutex<HashMap<Uuid, u8>>) -> u64 {
    counts
        .lock()
        .map(|counts| counts.values().map(|n| u64::from(*n)).sum())
        .unwrap_or(0)
}

fn open_now(relay: &Shared) -> Open {
    Open {
        sockets: crate::sync_socket::open_sockets(relay),
        uploads: running(&relay.uploads),
        downloads: running(&relay.downloads),
    }
}

fn minute_line(minute: &Minute, open: &Open) -> Option<String> {
    if *minute == Minute::default() && *open == Open::default() {
        return None;
    }

    Some(format!(
        "minute requests={} refused={} throttled={} full={} failed={} uploaded_bytes={} downloaded_bytes={} damaged_blobs={} unreadable_blobs={} sockets={} uploads={} downloads={}",
        minute.requests,
        minute.refused,
        minute.throttled,
        minute.full,
        minute.failed,
        minute.uploaded,
        minute.downloaded,
        minute.damaged,
        minute.unchecked,
        open.sockets,
        open.uploads,
        open.downloads,
    ))
}

pub async fn report_minutes(relay: App) {
    let mut ticks = tokio::time::interval(REPORT_EVERY);

    ticks.tick().await;

    loop {
        ticks.tick().await;

        if let Some(line) = minute_line(&relay.counts.minute(), &open_now(&relay)) {
            eprintln!("{line}");
        }
    }
}

pub fn started_line(relay: &Shared, address: &str) -> String {
    let registration = if relay.registration { "open" } else { "closed" };
    let quota = match crate::usage::reported_quota(relay.quota) {
        Some(bytes) => format!("{bytes} bytes"),
        None => "unlimited".into(),
    };

    format!(
        "listening on {address} registration={registration} account_quota={quota} account_max_blobs={}",
        relay.max_blobs
    )
}

pub async fn observe(State(relay): State<App>, request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let route = request.extensions().get::<MatchedPath>().cloned();
    let response = next.run(request).await;
    let status = response.status();

    if relay.counts.note(status) {
        let route = route.as_ref().map_or(UNROUTED, MatchedPath::as_str);

        eprintln!("failed {method} {route} status={}", status.as_u16());
    }

    response
}
