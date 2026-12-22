use super::{
    encrypted_files::{Local, stored_in},
    network::{self, Hold, Network, Rules},
    part_files,
    relay_blobs::{Refusal, download_checked, keep_fetched},
    transfers, uploads,
};

use crate::{
    drive::offline::{self, Fit, Need},
    notebook::vault::Vault,
    platform::app_lifecycle::power_constrained,
    sync::{
        icloud::{AppBackend, backend},
        session::renewed_access,
        stored_account::{UNCONFIRMED, for_space},
    },
};

use kladde_store::{Direction, JobState, Listing, PREFETCH, TransferJob};
use kladde_sync::{Backend, account::Access};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tauri::{AppHandle, Emitter, Manager, State};
use tokio::{sync::Notify, task::JoinSet};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PARALLEL_FILES: usize = 3;
const IDLE_CHECK: Duration = Duration::from_secs(60);
const OPEN_READ_POLL: Duration = Duration::from_millis(250);
const BUSY_WAITS: [u64; 4] = [1, 2, 4, 8];
const FIRST_BACKOFF_SECONDS: i64 = 2;
const MAX_BACKOFF_SECONDS: i64 = 60;
const MAX_BACKOFF_STEPS: u32 = 5;
const FIRST_MISSING_SECONDS: i64 = 5;
const MAX_MISSING_SECONDS: i64 = 600;
const MAX_MISSING_STEPS: u32 = 7;
const LOCAL_RETRY_SECONDS: i64 = 30;
const FULL_RETRY_SECONDS: i64 = 300;
const MAX_LISTED_JOBS: usize = 200;
const JOBS_EVENT: &str = "transfer-jobs";
const DOWNLOAD_CANCELLED: &str = "Download cancelled";
const NOT_UPLOADED: &str = "File not uploaded yet";
const NETWORK_PROBLEM: &str = "network";
const DEVICE_PROBLEM: &str = "device";

static WORK: Notify = Notify::const_new();
static OPEN_READS: AtomicUsize = AtomicUsize::new(0);
static DEVICE_FULL: AtomicBool = AtomicBool::new(false);
static RUNNING: Mutex<BTreeMap<Uuid, Running>> = Mutex::new(BTreeMap::new());

struct Running {
    token: CancellationToken,
    users: usize,
}

struct Claim {
    doc: Uuid,
    token: CancellationToken,
}

struct OpenRead {
    claim: Claim,
}

enum Stop {
    Stopped,
    Stale,
    Local,
    Full,
    Refused(Refusal),
}

#[derive(Serialize)]
pub struct JobView {
    space: Uuid,
    doc: Uuid,
    direction: Direction,
    state: JobState,
    priority: u8,
    error: Option<String>,
    hold: Option<Hold>,
}

#[derive(Serialize)]
pub struct JobList {
    jobs: Vec<JobView>,
    more: usize,
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        Self::Refused(refusal)
    }
}

impl Claim {
    fn new(doc: Uuid) -> Self {
        let token = RUNNING
            .lock()
            .map(|mut running| {
                let entry = running.entry(doc).or_insert_with(|| Running {
                    token: CancellationToken::new(),
                    users: 0,
                });

                if entry.token.is_cancelled() {
                    entry.token = CancellationToken::new();
                }

                entry.users += 1;

                entry.token.clone()
            })
            .unwrap_or_default();

        Self { doc, token }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let Ok(mut running) = RUNNING.lock() else {
            return;
        };

        let Some(entry) = running.get_mut(&self.doc) else {
            return;
        };

        entry.users = entry.users.saturating_sub(1);

        if entry.users == 0 {
            running.remove(&self.doc);
        }
    }
}

impl OpenRead {
    fn begin(doc: Uuid) -> Self {
        OPEN_READS.fetch_add(1, Ordering::SeqCst);

        Self {
            claim: Claim::new(doc),
        }
    }
}

impl Drop for OpenRead {
    fn drop(&mut self) {
        OPEN_READS.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn unix_now() -> i64 {
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH);

    elapsed.map_or(0, |time| time.as_secs() as i64)
}

pub fn wake() {
    WORK.notify_one();
}

pub fn retry_deferred(app: &AppHandle) {
    let vault = app.state::<Vault>();
    let _ = vault.access(app, |store| store.retry_deferred_downloads());

    wake();
}

pub fn space_freed(app: &AppHandle) {
    DEVICE_FULL.store(false, Ordering::SeqCst);
    retry_deferred(app);
}

pub fn interrupt() {
    if let Ok(running) = RUNNING.lock() {
        running.values().for_each(|entry| entry.token.cancel());
    }
}

fn cancel_running(doc: Uuid) {
    if let Ok(running) = RUNNING.lock()
        && let Some(entry) = running.get(&doc)
    {
        entry.token.cancel();
    }
}

async fn after_open_reads() {
    while OPEN_READS.load(Ordering::SeqCst) > 0 {
        tokio::time::sleep(OPEN_READ_POLL).await;
    }
}

async fn renewed(
    app: &AppHandle,
    vault: &Vault,
    backend: &AppBackend,
    access: &Access,
) -> Result<Access, String> {
    let Backend::Relay(client) = backend else {
        return Err(Refusal::Expired.reason().into());
    };

    renewed_access(app, vault, client, access).await
}

pub async fn fetch_opened(
    app: &AppHandle,
    vault: &Vault,
    client: &AppBackend,
    access: &Access,
    id: Uuid,
    doc: Uuid,
    listing: Listing,
) -> Result<Local, String> {
    let read = OpenRead::begin(doc);
    let token = read.claim.token.clone();
    let mut fresh: Option<Access> = None;

    for wait in BUSY_WAITS.iter().map(Some).chain([None]) {
        let current = fresh.as_ref().unwrap_or(access);
        let attempt = tokio::select! {
            () = token.cancelled() => return Err(DOWNLOAD_CANCELLED.into()),
            fetched = download_checked(client, current, id, doc, listing) => fetched,
        };

        match (attempt, wait) {
            (Ok(local), _) => return Ok(local),
            (Err(Refusal::Busy), Some(seconds)) => {
                tokio::time::sleep(Duration::from_secs(*seconds)).await;
            }
            (Err(Refusal::Expired), Some(_)) if fresh.is_none() => {
                let renewed = renewed(app, vault, client, current).await;

                fresh = Some(renewed.map_err(|_| Refusal::Expired.reason())?);
            }
            (Err(Refusal::Missing), _) => return Err(NOT_UPLOADED.into()),
            (Err(refusal), _) => return Err(refusal.reason().into()),
        }
    }

    Err(Refusal::Busy.reason().into())
}

pub(super) fn backoff(attempts: u32) -> i64 {
    (FIRST_BACKOFF_SECONDS << attempts.min(MAX_BACKOFF_STEPS)).min(MAX_BACKOFF_SECONDS)
}

fn missing_backoff(attempts: u32) -> i64 {
    (FIRST_MISSING_SECONDS << attempts.min(MAX_MISSING_STEPS)).min(MAX_MISSING_SECONDS)
}

pub(super) fn retry_after(refusal: Refusal, attempts: u32) -> Option<i64> {
    match refusal {
        Refusal::Missing => Some(missing_backoff(attempts)),
        Refusal::Unreachable | Refusal::Busy | Refusal::Expired => Some(backoff(attempts)),
        Refusal::Denied | Refusal::Invalid => None,
    }
}

pub(super) fn held(job: &TransferJob, network: Network, rules: Rules, full: bool) -> Option<Hold> {
    if job.direction != Direction::Down || job.state != JobState::Queued {
        return None;
    }

    network::hold(network, rules, job.size).or(full.then_some(Hold::Device))
}

pub(super) fn waits_for_power(job: &TransferJob, constrained: bool) -> bool {
    constrained
        && job.priority == PREFETCH
        && job.direction == Direction::Down
        && job.state == JobState::Queued
}

fn next_job(app: &AppHandle, busy: &BTreeSet<Uuid>) -> Option<TransferJob> {
    if transfers::halted() {
        return None;
    }

    let vault = app.state::<Vault>();
    let rules = vault
        .access(app, |store| offline::transfer_rules(store))
        .ok()?;
    let largest = network::largest_allowed(network::current(), rules)?;
    let mut next = vault
        .access(app, |store| {
            store.next_downloads(unix_now(), 1, busy, largest)
        })
        .ok()?;

    next.pop()
        .filter(|job| !waits_for_power(job, power_constrained()))
}

fn missing_parts(
    store: &kladde_store::Store,
    dir: &std::path::Path,
    space: Uuid,
    parts: &[Uuid],
) -> Result<Vec<Uuid>, String> {
    let mut missing = Vec::new();

    for part in parts {
        if !stored_in(store, dir, space, *part)? {
            missing.push(*part);
        }
    }

    Ok(missing)
}

fn without_access(problem: String) -> Stop {
    if problem == UNCONFIRMED {
        Stop::Local
    } else {
        Refusal::Denied.into()
    }
}

pub(super) fn keeps_going(queued: bool, network: Network, rules: Rules, size: u64) -> bool {
    queued && network::hold(network, rules, size).is_none()
}

fn is_still_wanted(app: &AppHandle, vault: &Vault, job: &TransferJob) -> Result<bool, Stop> {
    let (queued, rules) = vault
        .access(app, |store| {
            Ok((
                store.download_queued(job.doc)?,
                offline::transfer_rules(store)?,
            ))
        })
        .map_err(|_| Stop::Local)?;

    Ok(keeps_going(queued, network::current(), rules, job.size))
}

async fn fetch_parts(
    app: &AppHandle,
    job: &TransferJob,
    token: &CancellationToken,
) -> Result<Uuid, Stop> {
    let vault = app.state::<Vault>();
    let mut access = for_space(&vault, app, job.space).map_err(without_access)?;
    let dir = part_files::folder(app).map_err(|_| Stop::Local)?;
    let current = vault
        .access(app, |store| store.current_revision(job.space, job.doc))
        .map_err(|_| Stop::Local)?;
    let Some(revision) = current.filter(|revision| Some(revision.id) == job.revision) else {
        return Err(Stop::Stale);
    };

    if access.space != job.space {
        return Err(Refusal::Invalid.into());
    }

    let client = backend(&vault, app).map_err(|_| Refusal::Unreachable)?;
    let missing = vault
        .with(app, |store| {
            missing_parts(store, &dir, job.space, &revision.parts)
        })
        .map_err(|_| Stop::Local)?;
    let _expected = transfers::Expected::new(
        transfers::Direction::Down,
        job.space,
        job.doc,
        missing,
        offline::PART_ESTIMATE,
    );

    for part in &revision.parts {
        let stored = vault.with(app, |store| stored_in(store, &dir, job.space, *part));

        if stored.map_err(|_| Stop::Local)? {
            continue;
        }

        after_open_reads().await;

        if token.is_cancelled() || transfers::halted() || !is_still_wanted(app, &vault, job)? {
            return Err(Stop::Stopped);
        }

        if offline::make_room(app, &vault, job.space, job.doc, Need::Background) != Fit::Keep {
            return Err(Stop::Full);
        }

        DEVICE_FULL.store(false, Ordering::SeqCst);

        match fetch_one(app, &vault, &access, &client, job, *part, token).await {
            Err(Stop::Refused(Refusal::Expired)) => {
                access = renewed(app, &vault, &client, &access)
                    .await
                    .map_err(|_| Refusal::Expired)?;
                fetch_one(app, &vault, &access, &client, job, *part, token).await?;
            }
            fetched => fetched?,
        }
    }

    Ok(revision.id)
}

async fn fetch_one(
    app: &AppHandle,
    vault: &Vault,
    access: &Access,
    client: &AppBackend,
    job: &TransferJob,
    part: Uuid,
    token: &CancellationToken,
) -> Result<(), Stop> {
    let listing = vault
        .access(app, |store| store.blob_listing(job.space, job.doc, part))
        .map_err(|_| Stop::Local)?;

    if listing == Listing::Unlisted {
        return Err(Refusal::Invalid.into());
    }

    let item = tokio::select! {
        () = token.cancelled() => return Err(Stop::Stopped),
        fetched = download_checked(client, access, part, job.doc, listing) => fetched?,
    };

    if !still_queued(app, job.doc) {
        return Err(Stop::Stopped);
    }

    keep_fetched(app, vault, access, &item).map_err(|_| Stop::Local)
}

fn settle(app: &AppHandle, job: &TransferJob, outcome: Result<Uuid, Stop>) {
    let vault = app.state::<Vault>();
    let now = unix_now();
    let revision = job.revision.unwrap_or_default();

    let _ = vault.access(app, |store| match outcome {
        Ok(done) => store.finish_download(job.doc, done),
        Err(Stop::Stopped) => Ok(()),
        Err(Stop::Stale) => store.finish_download(job.doc, revision),
        Err(Stop::Local) => store.defer_download(job.doc, now + LOCAL_RETRY_SECONDS),
        Err(Stop::Full) => {
            DEVICE_FULL.store(true, Ordering::SeqCst);

            store.defer_download(job.doc, now + FULL_RETRY_SECONDS)
        }
        Err(Stop::Refused(refusal)) => match retry_after(refusal, job.attempts) {
            Some(seconds) => store.defer_download(job.doc, now + seconds),
            None => store.fail_transfer(job.doc, Direction::Down, refusal.reason()),
        },
    });
}

fn still_queued(app: &AppHandle, doc: Uuid) -> bool {
    let vault = app.state::<Vault>();
    let queued = vault.access(app, |store| store.download_queued(doc));

    queued.unwrap_or(false)
}

async fn download_file(app: AppHandle, job: TransferJob) -> Uuid {
    let claim = Claim::new(job.doc);
    let outcome = if still_queued(&app, job.doc) {
        fetch_parts(&app, &job, &claim.token).await
    } else {
        Err(Stop::Stopped)
    };

    settle(&app, &job, outcome);

    job.doc
}

async fn round(app: &AppHandle) {
    let mut running = JoinSet::new();
    let mut busy = BTreeSet::new();

    loop {
        while running.len() < PARALLEL_FILES {
            let Some(job) = next_job(app, &busy) else {
                break;
            };

            busy.insert(job.doc);
            running.spawn(download_file(app.clone(), job));
        }

        let may_start_more = running.len() < PARALLEL_FILES;

        tokio::select! {
            done = running.join_next() => {
                let Some(done) = done else {
                    return;
                };

                if let Ok(doc) = done {
                    busy.remove(&doc);
                }

                announce(app);
            }
            () = WORK.notified(), if may_start_more => {}
            () = tokio::time::sleep(until_next_retry(app)), if may_start_more => {}
        }
    }
}

fn has_waiting(app: &AppHandle) -> bool {
    let vault = app.state::<Vault>();

    vault
        .access(app, |store| {
            store.next_downloads(i64::MAX, 1, &BTreeSet::new(), u64::MAX)
        })
        .is_ok_and(|jobs| !jobs.is_empty())
}

pub(super) fn download_problem(online: bool, full: bool, waiting: bool) -> Option<&'static str> {
    if !waiting {
        return None;
    }

    if !online {
        return Some(NETWORK_PROBLEM);
    }

    full.then_some(DEVICE_PROBLEM)
}

fn refresh_problem(app: &AppHandle) {
    let problem = download_problem(
        network::current().online,
        DEVICE_FULL.load(Ordering::SeqCst),
        has_waiting(app),
    );

    transfers::set_download_problem(problem);
}

pub fn announce(app: &AppHandle) {
    let _ = app.emit(JOBS_EVENT, ());
}

pub fn network_changed(app: &AppHandle) {
    refresh_problem(app);
    announce(app);
    wake();
}

fn until_next_retry(app: &AppHandle) -> Duration {
    let now = unix_now();
    let vault = app.state::<Vault>();
    let next = vault.access(app, |store| store.next_download_retry(now));
    let Ok(Some(due)) = next else {
        return IDLE_CHECK;
    };

    let seconds = u64::try_from(due.saturating_sub(now)).unwrap_or(0).max(1);

    Duration::from_secs(seconds).min(IDLE_CHECK)
}

pub async fn run(app: AppHandle) {
    offline::reconcile(&app);

    loop {
        round(&app).await;
        refresh_problem(&app);

        tokio::select! {
            () = WORK.notified() => {}
            () = tokio::time::sleep(until_next_retry(&app)) => {}
        }
    }
}

fn view(job: TransferJob, network: Network, rules: Rules, constrained: bool) -> JobView {
    let hold = held(&job, network, rules, DEVICE_FULL.load(Ordering::SeqCst))
        .or_else(|| waits_for_power(&job, constrained).then_some(Hold::Power));

    JobView {
        space: job.space,
        doc: job.doc,
        direction: job.direction,
        state: job.state,
        priority: job.priority,
        error: job.error,
        hold,
    }
}

fn held_view((doc, space, hold): (Uuid, Uuid, Hold)) -> JobView {
    JobView {
        space,
        doc,
        direction: Direction::Up,
        state: JobState::Queued,
        priority: kladde_store::PINNED,
        error: None,
        hold: Some(hold),
    }
}

pub(super) fn listed(mut jobs: Vec<JobView>) -> JobList {
    let more = jobs.len().saturating_sub(MAX_LISTED_JOBS);

    jobs.truncate(MAX_LISTED_JOBS);

    JobList { jobs, more }
}

#[tauri::command(async)]
pub fn transfer_jobs(app: AppHandle, vault: State<Vault>) -> Result<JobList, String> {
    let (stored, rules) = vault.access(&app, |store| {
        Ok((store.transfer_jobs()?, offline::transfer_rules(store)?))
    })?;
    let network = network::current();
    let constrained = power_constrained();
    let held = app.state::<uploads::Uploads>().held();
    let jobs = stored
        .into_iter()
        .map(|job| view(job, network, rules, constrained))
        .chain(held.into_iter().map(held_view))
        .collect();

    Ok(listed(jobs))
}

fn restart(app: &AppHandle, vault: &Vault, doc: Uuid, direction: Direction) -> Result<(), String> {
    match direction {
        Direction::Down => wake(),
        Direction::Up => {
            let space = vault.access(app, |store| store.revision(doc))?;

            if let Some((space, _, _)) = space {
                uploads::resume(app);
                uploads::start_upload(app, space);
            }
        }
    }

    announce(app);

    Ok(())
}

fn leave_out_upload(app: &AppHandle, vault: &Vault, doc: Uuid) -> Result<(), String> {
    if let Some((space, _, _)) = vault.access(app, |store| store.revision(doc))? {
        uploads::leave_out(app, space, doc);
    }

    Ok(())
}

#[tauri::command(async)]
pub fn pause_file_transfer(
    app: AppHandle,
    vault: State<Vault>,
    doc: Uuid,
    direction: Direction,
) -> Result<bool, String> {
    let paused = vault.access(&app, |store| store.pause_transfer(doc, direction))?;

    match direction {
        Direction::Down => cancel_running(doc),
        Direction::Up => leave_out_upload(&app, &vault, doc)?,
    }

    announce(&app);

    Ok(paused)
}

#[tauri::command(async)]
pub fn resume_file_transfer(
    app: AppHandle,
    vault: State<Vault>,
    doc: Uuid,
    direction: Direction,
) -> Result<bool, String> {
    let resumed = vault.access(&app, |store| store.resume_transfer(doc, direction))?;

    restart(&app, &vault, doc, direction)?;

    Ok(resumed)
}

#[tauri::command(async)]
pub fn retry_file_transfer(
    app: AppHandle,
    vault: State<Vault>,
    doc: Uuid,
    direction: Direction,
) -> Result<bool, String> {
    let retried = vault.access(&app, |store| store.retry_transfer(doc, direction))?;

    restart(&app, &vault, doc, direction)?;

    Ok(retried)
}

#[tauri::command(async)]
pub fn cancel_file_transfer(app: AppHandle, vault: State<Vault>, doc: Uuid) -> Result<(), String> {
    vault.access(&app, |store| store.cancel_download(doc))?;
    cancel_running(doc);
    announce(&app);
    wake();

    Ok(())
}

#[tauri::command(async)]
pub fn cancel_downloads(app: AppHandle, vault: State<Vault>) -> Result<usize, String> {
    let cancelled = vault.access(&app, |store| store.cancel_downloads())?;

    cancelled.iter().copied().for_each(cancel_running);
    announce(&app);
    wake();

    Ok(cancelled.len())
}

#[cfg(test)]
mod tests;
