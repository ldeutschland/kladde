use super::{
    background_uploads,
    cloud_parts::put_sealed,
    counted_upload::send_part,
    downloads,
    encrypted_files::{Local, read_local, seal_for_upload},
    network::{self, Hold, Network, Rules},
    part_files::{self, INVALID_LOCAL_FILE},
    relay_blobs::{endpoint, fetch_blob},
    shared_texts, transfer_gate,
    transfers::{self, Direction, Planned, Watched},
};

use crate::{
    drive::offline::transfer_rules,
    notebook::vault::Vault,
    platform::app_lifecycle::may_derive,
    sync::{
        icloud::{AppBackend, backend},
        session::{current_token, renew_session},
        stored_account::{for_space, syncs_here},
    },
};

use kladde_store::DRIVE;
use kladde_sync::{Backend, account::Access, transfer_time};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use tauri::{AppHandle, Emitter, Manager, State};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const STORAGE_FULL: &str = "Sync server storage full";
const UPLOAD_DENIED: &str = "Upload denied";
const UPLOAD_CHECK_FAILED: &str = "Upload check failed";
const UPLOAD_REFUSED: &str = "Upload refused";
const UPLOAD_FAILED: &str = "Upload failed";
const BLOB_CONFLICT: &str = "Blob conflict";
pub const ACCESS_CHANGED: &str = "Sync access changed";
const UPLOADS_UNAVAILABLE: &str = "Uploads unavailable";
const RETRY_SECONDS: [u64; 6] = [15, 30, 60, 120, 240, 300];
const VERIFY_EVERY: Duration = Duration::from_secs(60 * 60);
const TEXTS_PER_ROUND: usize = 64;
const ROUND_TIME: Duration = Duration::from_secs(10);
const PARALLEL_UPLOADS: usize = 2;
const SOON_DELAY: Duration = Duration::from_millis(1500);
const PAUSED_KEY: &str = "transfers-paused";
const PAUSED_MARK: &[u8] = &[1];

#[derive(Default)]
struct Pause {
    failures: usize,
    until: Option<Instant>,
}

#[derive(Default)]
pub struct Uploads {
    busy: tokio::sync::Mutex<()>,
    lease: Mutex<CancellationToken>,
    again: Mutex<VecDeque<Uuid>>,
    pauses: Mutex<HashMap<Uuid, Pause>>,
    verified: Mutex<HashMap<Uuid, Instant>>,
    held: Mutex<BTreeMap<Uuid, (Uuid, Hold)>>,
}

type Waiting = Vec<(Uuid, Option<Uuid>)>;

struct Queue {
    sendable: Waiting,
    processing: Waiting,
}

#[derive(Default)]
struct Sorted {
    kept: Waiting,
    processing: Waiting,
    held: BTreeMap<Uuid, Hold>,
}

enum Round {
    Done,
    More,
}

enum Sent {
    Marked,
    Skipped,
}

struct Job<'a> {
    app: &'a AppHandle,
    uploads: &'a Uploads,
    lease: CancellationToken,
    client: AppBackend,
}

struct Sending {
    started: Instant,
    stopped: AtomicBool,
    taken: AtomicUsize,
}

struct RoundSent {
    marked: usize,
    unfinished: bool,
}

#[derive(Clone, Serialize)]
struct FileStatus {
    space: Uuid,
    problem: Option<&'static str>,
}

pub fn resume(app: &AppHandle) {
    if let Some(uploads) = app.try_state::<Uploads>()
        && let Ok(mut pauses) = uploads.pauses.lock()
    {
        pauses.clear();
    }
}

pub fn restart(app: &AppHandle) {
    resume(app);

    if let Some(drive) = crate::sync::drive_sync::followed() {
        start_upload(app, drive);
    }
}

pub fn verify_again(app: &AppHandle, space: Uuid) {
    if let Some(uploads) = app.try_state::<Uploads>()
        && let Ok(mut verified) = uploads.verified.lock()
    {
        verified.remove(&space);
    }
}

pub fn verify_all_again(app: &AppHandle) {
    if let Some(uploads) = app.try_state::<Uploads>()
        && let Ok(mut verified) = uploads.verified.lock()
    {
        verified.clear();
    }
}

pub fn start_upload(app: &AppHandle, space: Uuid) {
    let app = app.clone();

    tauri::async_runtime::spawn(async move { upload_pending(&app, space).await });
}

static SOON: Mutex<BTreeSet<Uuid>> = Mutex::new(BTreeSet::new());

fn starts_later(space: Uuid) -> bool {
    SOON.lock().is_ok_and(|mut soon| soon.insert(space))
}

pub fn start_upload_soon(app: &AppHandle, space: Uuid) {
    if !starts_later(space) {
        return;
    }

    let app = app.clone();

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SOON_DELAY).await;

        if let Ok(mut soon) = SOON.lock() {
            soon.remove(&space);
        }

        upload_pending(&app, space).await;
    });
}

pub fn may_upload(app: &AppHandle, space: Uuid) -> bool {
    let paused = app
        .try_state::<Uploads>()
        .is_none_or(|uploads| uploads.paused(space));

    !paused && !transfers::halted()
}

fn retry_later(app: &AppHandle, space: Uuid, delay: Duration) {
    let app = app.clone();

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        upload_pending(&app, space).await;
    });
}

pub fn change_access<T>(
    app: &AppHandle,
    change: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let uploads = app.state::<Uploads>();
    let outcome = uploads.change_access(change);

    uploads.forget_planned(app);
    background_uploads::cancel();

    for space in transfers::troubled_spaces() {
        announce(app, space, None);
    }

    outcome
}

pub fn leave_out(app: &AppHandle, space: Uuid, doc: Uuid) {
    app.state::<Uploads>().release(doc);
    transfers::drop_file(Direction::Up, space, doc);
}

async fn upload_pending(app: &AppHandle, space: Uuid) {
    let uploads = app.state::<Uploads>();

    if uploads.paused(space) || transfers::halted() || background_uploads::handed_off() {
        return;
    }

    uploads.ask_again(space);

    while uploads.is_asked() && !transfers::halted() {
        if !upload_asked(app, &uploads).await {
            return;
        }
    }
}

async fn upload_asked(app: &AppHandle, uploads: &Uploads) -> bool {
    let Ok(_busy) = uploads.busy.try_lock() else {
        return false;
    };

    let Some(lease) = uploads.current_lease() else {
        return false;
    };

    let Ok(client) = backend(&app.state::<Vault>(), app) else {
        return false;
    };

    let _hold = crate::platform::app_lifecycle::Hold::new();
    let job = Job {
        app,
        uploads,
        lease: lease.clone(),
        client,
    };

    tokio::select! {
        () = lease.cancelled() => {}
        () = upload_spaces(&job) => {}
    }

    if lease.is_cancelled() && !transfers::paused() {
        uploads.forget_planned(app);
    }

    !lease.is_cancelled()
}

async fn upload_spaces(job: &Job<'_>) {
    while let Some(space) = job.uploads.asked_again() {
        if upload_round(job, space).await {
            job.uploads.ask_again(space);
        }

        if job.lease.is_cancelled() {
            return;
        }
    }
}

fn stopped_syncing(app: &AppHandle, space: Uuid) -> bool {
    syncs_here(&app.state::<Vault>(), app, space).is_ok_and(|syncs| !syncs)
}

async fn upload_round(job: &Job<'_>, space: Uuid) -> bool {
    if stopped_syncing(job.app, space) {
        job.uploads.settle(space, true);
        announce(job.app, space, None);

        return false;
    }

    let outcome = renewed_upload(job, space).await;

    if job.lease.is_cancelled() {
        return false;
    }

    job.uploads.settle(space, outcome.is_ok());
    announce(job.app, space, problem_of(outcome.as_ref().err()));

    if outcome.is_err() {
        retry_later(job.app, space, job.uploads.paused_for(space));
    }

    matches!(outcome, Ok(Round::More))
}

async fn renewed_upload(job: &Job<'_>, space: Uuid) -> Result<Round, String> {
    let vault = job.app.state::<Vault>();
    let used = current_token(&vault, job.app);
    let outcome = upload_all(job, space).await;

    if !outcome
        .as_ref()
        .is_err_and(|problem| problem == UPLOAD_DENIED)
    {
        return outcome;
    }

    let Backend::Relay(http) = &job.client else {
        return outcome;
    };

    match renew_session(&vault, job.app, http, &used).await {
        Ok(()) => upload_all(job, space).await,
        Err(_) => outcome,
    }
}

impl Uploads {
    pub(super) fn current_lease(&self) -> Option<CancellationToken> {
        self.lease.lock().ok().map(|lease| lease.clone())
    }

    pub(super) fn change_access<T>(
        &self,
        change: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let mut lease = self.lease.lock().map_err(|_| UPLOADS_UNAVAILABLE)?;
        let outcome = change();

        lease.cancel();
        *lease = CancellationToken::new();

        outcome
    }

    pub(super) fn while_leased<T>(
        &self,
        lease: &CancellationToken,
        work: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let _unchanged = self.lease.lock().map_err(|_| ACCESS_CHANGED)?;

        if lease.is_cancelled() {
            return Err(ACCESS_CHANGED.into());
        }

        work()
    }

    pub(super) fn interrupt(&self) -> Result<(), String> {
        self.change_access(|| Ok(()))
    }

    fn ask_again(&self, space: Uuid) {
        if let Ok(mut again) = self.again.lock()
            && !again.contains(&space)
        {
            again.push_back(space);
        }
    }

    fn asked_again(&self) -> Option<Uuid> {
        self.again.lock().ok()?.pop_front()
    }

    fn is_asked(&self) -> bool {
        self.again.lock().is_ok_and(|again| !again.is_empty())
    }

    fn verification_due(&self, space: Uuid) -> bool {
        let Ok(verified) = self.verified.lock() else {
            return true;
        };

        verified
            .get(&space)
            .is_none_or(|at| at.elapsed() >= VERIFY_EVERY)
    }

    fn note_verified(&self, space: Uuid) {
        if let Ok(mut verified) = self.verified.lock() {
            verified.insert(space, Instant::now());
        }
    }

    fn paused_until(&self, space: Uuid) -> Option<Instant> {
        let pauses = self.pauses.lock().ok()?;

        pauses.get(&space)?.until
    }

    fn paused(&self, space: Uuid) -> bool {
        self.paused_until(space)
            .is_some_and(|until| until > Instant::now())
    }

    fn paused_for(&self, space: Uuid) -> Duration {
        self.paused_until(space).map_or(Duration::ZERO, |until| {
            until.saturating_duration_since(Instant::now())
        })
    }

    fn settle(&self, space: Uuid, done: bool) {
        let Ok(mut pauses) = self.pauses.lock() else {
            return;
        };

        if done {
            pauses.remove(&space);

            return;
        }

        let pause = pauses.entry(space).or_default();
        let step = pause.failures.min(RETRY_SECONDS.len() - 1);

        pause.failures += 1;
        pause.until = Some(Instant::now() + Duration::from_secs(RETRY_SECONDS[step]));
    }

    pub fn held(&self) -> Vec<(Uuid, Uuid, Hold)> {
        let Ok(held) = self.held.lock() else {
            return Vec::new();
        };

        held.iter()
            .map(|(doc, (space, hold))| (*doc, *space, *hold))
            .collect()
    }

    fn hold_back(&self, space: Uuid, docs: BTreeMap<Uuid, Hold>) {
        let Ok(mut held) = self.held.lock() else {
            return;
        };

        held.retain(|_, (owner, _)| *owner != space);
        held.extend(docs.into_iter().map(|(doc, hold)| (doc, (space, hold))));
    }

    fn release(&self, doc: Uuid) -> bool {
        self.held
            .lock()
            .is_ok_and(|mut held| held.remove(&doc).is_some())
    }

    fn forget_planned(&self, app: &AppHandle) {
        if let Ok(mut held) = self.held.lock() {
            held.clear();
        }

        transfers::abandon_all(Direction::Up);
        downloads::announce(app);
    }
}

fn announce(app: &AppHandle, space: Uuid, problem: Option<&'static str>) {
    if transfers::set_problem(space, problem) {
        let _ = app.emit("sync-files", FileStatus { space, problem });
    }
}

fn problem_of(problem: Option<&String>) -> Option<&'static str> {
    match problem {
        None => None,
        Some(problem) if problem == STORAGE_FULL => Some("full"),
        Some(_) if !network::current().online => Some("network"),
        Some(_) => Some("files"),
    }
}

fn ends_job(problem: &str) -> bool {
    [STORAGE_FULL, UPLOAD_DENIED, ACCESS_CHANGED].contains(&problem)
}

pub(super) fn fails_one_file(problem: &str) -> bool {
    [INVALID_LOCAL_FILE, BLOB_CONFLICT, UPLOAD_REFUSED].contains(&problem)
}

fn drive_sizes(
    job: &Job<'_>,
    vault: &Vault,
    waiting: &Waiting,
) -> Result<BTreeMap<Uuid, u64>, String> {
    let docs: BTreeSet<Uuid> = waiting.iter().filter_map(|(_, doc)| *doc).collect();

    vault.access(job.app, |store| {
        docs.iter()
            .map(|doc| Ok((*doc, store.drive_size(*doc)?.unwrap_or(0))))
            .collect()
    })
}

struct Holding {
    stopped: BTreeSet<Uuid>,
    processing: BTreeSet<Uuid>,
    rules: Rules,
    network: Network,
}

#[derive(Debug, PartialEq, Eq)]
enum Placement {
    Upload,
    Skip,
    Hold(Hold),
}

impl Holding {
    fn placement(&self, doc: Uuid, size: u64) -> Placement {
        if self.stopped.contains(&doc) {
            return Placement::Skip;
        }

        if self.processing.contains(&doc) {
            return Placement::Hold(Hold::Processing);
        }

        match network::hold(self.network, self.rules, size) {
            Some(Hold::Wifi) => Placement::Hold(Hold::Wifi),
            _ => Placement::Upload,
        }
    }
}

fn holding(job: &Job<'_>, vault: &Vault, space: Uuid) -> Result<Holding, String> {
    let gated = may_derive();

    vault.access(job.app, |store| {
        Ok(Holding {
            stopped: store.stopped_uploads(space)?,
            processing: match gated {
                true => store.processing_files(space)?,
                false => BTreeSet::new(),
            },
            rules: transfer_rules(store)?,
            network: network::current(),
        })
    })
}

impl Sorted {
    fn place(&mut self, part: Uuid, doc: Uuid, placement: Placement) {
        match placement {
            Placement::Upload => self.kept.push((part, Some(doc))),
            Placement::Skip => {}
            Placement::Hold(hold) => {
                self.held.insert(doc, hold);

                if hold == Hold::Processing {
                    self.processing.push((part, Some(doc)));
                }
            }
        }
    }
}

pub(super) fn upload_order(
    mut waiting: Waiting,
    sizes: &BTreeMap<Uuid, u64>,
    derived: &BTreeSet<Uuid>,
) -> Waiting {
    waiting.sort_by_key(|(part, doc)| {
        let size = doc.and_then(|doc| sizes.get(&doc).copied()).unwrap_or(0);

        (size, *doc, derived.contains(part))
    });

    waiting
}

fn drive_uploads(
    job: &Job<'_>,
    vault: &Vault,
    space: Uuid,
    waiting: Waiting,
) -> Result<Queue, String> {
    let holding = holding(job, vault, space)?;
    let derived = vault.access(job.app, |store| store.derived_parts(space))?;
    let sizes = drive_sizes(job, vault, &waiting)?;
    let mut sorted = Sorted::default();

    for (part, doc) in waiting {
        match doc {
            None => sorted.kept.push((part, None)),
            Some(doc) => {
                let size = sizes.get(&doc).copied().unwrap_or(0);

                sorted.place(part, doc, holding.placement(doc, size));
            }
        }
    }

    job.uploads.hold_back(space, sorted.held);

    Ok(Queue {
        sendable: upload_order(sorted.kept, &sizes, &derived),
        processing: sorted.processing,
    })
}

fn fail_file(job: &Job<'_>, vault: &Vault, doc: Uuid, problem: &str) {
    let _ = vault.access(job.app, |store| {
        store.fail_transfer(doc, kladde_store::Direction::Up, problem)
    });

    downloads::announce(job.app);
}

async fn upload_all(job: &Job<'_>, space: Uuid) -> Result<Round, String> {
    let app = job.app;
    let vault = app.state::<Vault>();
    let access = for_space(&vault, app, space)?;
    let due = job.uploads.verification_due(space);
    let checked = if due {
        checked_parts(app, &vault, &job.client, &access).await?
    } else {
        None
    };

    let drive = vault
        .access(app, |store| store.root_kind(space))?
        .as_deref()
        == Some(DRIVE);
    let waiting = waiting_uploads(app, &vault, &access, checked)?;
    let queue = if drive {
        drive_uploads(job, &vault, space, waiting)?
    } else {
        Queue {
            sendable: waiting,
            processing: Vec::new(),
        }
    };

    if due {
        job.uploads.note_verified(space);
    }

    plan_uploads(app, &access, &queue)?;
    let outcome = upload_parts(job, &vault, &access, queue.sendable, drive).await;

    if outcome.as_ref().is_err_and(|problem| ends_job(problem)) {
        return outcome.map(|_| Round::Done);
    }

    if let Err(problem) = share_texts(job, &vault, &access).await
        && ends_job(&problem)
    {
        return Err(problem);
    }

    outcome.map(|sent| match sent.unfinished && sent.marked > 0 {
        true => Round::More,
        false => Round::Done,
    })
}

impl Sending {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            stopped: AtomicBool::new(false),
            taken: AtomicUsize::new(0),
        }
    }

    fn takes_more(&self) -> bool {
        self.started.elapsed() < ROUND_TIME && !self.stopped.load(Ordering::SeqCst)
    }

    fn take(&self) {
        self.taken.fetch_add(1, Ordering::SeqCst);
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    fn left_some(&self, waiting: usize) -> bool {
        self.taken.load(Ordering::SeqCst) < waiting
    }
}

async fn upload_parts(
    job: &Job<'_>,
    vault: &Vault,
    access: &Access,
    waiting: Waiting,
    drive: bool,
) -> Result<RoundSent, String> {
    use futures_util::{StreamExt, future::ready};

    let count = waiting.len();
    let sending = Sending::new();
    let mut uploads = futures_util::stream::iter(waiting)
        .take_while(|_| ready(sending.takes_more()))
        .map(|(part, doc)| {
            sending.take();

            async move { (doc, upload_one(job, vault, access, part).await) }
        })
        .buffer_unordered(PARALLEL_UPLOADS);
    let mut marked = 0;
    let mut problem = None;

    while let Some((doc, result)) = uploads.next().await {
        match (result, doc) {
            (Ok(Sent::Marked), _) => marked += 1,
            (Ok(Sent::Skipped), Some(doc)) => {
                transfers::drop_file(Direction::Up, access.space, doc)
            }
            (Ok(Sent::Skipped), None) => {}
            (Err(found), _) if ends_job(&found) => return Err(found),
            (Err(found), Some(doc)) if drive && fails_one_file(&found) => {
                fail_file(job, vault, doc, &found);
                transfers::drop_file(Direction::Up, access.space, doc);
            }
            (Err(found), _) => {
                sending.stop();
                problem = Some(found);
            }
        }
    }

    let unfinished = sending.left_some(count);

    problem.map_or(Ok(RoundSent { marked, unfinished }), Err)
}

fn plan_uploads(app: &AppHandle, access: &Access, queue: &Queue) -> Result<(), String> {
    let dir = part_files::folder(app)?;
    let planned: Vec<Planned> = planned_parts(&dir, &queue.sendable, false)
        .chain(planned_parts(&dir, &queue.processing, true))
        .collect();

    transfers::plan(Direction::Up, access.space, &planned);

    Ok(())
}

fn planned_parts<'a>(
    dir: &'a Path,
    waiting: &'a Waiting,
    held: bool,
) -> impl Iterator<Item = Planned> + 'a {
    waiting.iter().filter_map(move |(part, doc)| {
        Some(Planned {
            part: *part,
            doc: (*doc)?,
            size: part_files::size(dir, *part)?,
            held,
        })
    })
}

async fn share_texts(job: &Job<'_>, vault: &Vault, access: &Access) -> Result<(), String> {
    for _ in 0..TEXTS_PER_ROUND {
        let Some(item) = shared_texts::next_unshared(job.app, vault, access)? else {
            return Ok(());
        };

        let (doc, file) = (item.doc, item.file);
        let (id, body) = job
            .uploads
            .while_leased(&job.lease, || shared_texts::sealed_text(access, item))?;

        shared_outcome(send_text(&job.client, access, doc, file, id, body).await?)?;
        shared_texts::mark_uploaded(job.app, vault, access, doc, file, id)?;
    }

    Ok(())
}

async fn send_text(
    client: &AppBackend,
    access: &Access,
    doc: Uuid,
    file: Uuid,
    id: Uuid,
    body: Vec<u8>,
) -> Result<reqwest::StatusCode, String> {
    let status = send_blob(client, access, id, body.clone()).await?;

    if status != reqwest::StatusCode::CONFLICT
        || shared_texts::relay_holds_valid(client, access, doc, file).await
    {
        return Ok(status);
    }

    kladde_sync::engine::erase_blob(client, access, id)
        .await
        .map_err(|e| match e {
            kladde_sync::Error::Auth => UPLOAD_DENIED.to_string(),
            _ => "Upload failed".to_string(),
        })?;

    send_blob(client, access, id, body).await
}

fn shared_outcome(status: reqwest::StatusCode) -> Result<(), String> {
    use reqwest::StatusCode;

    match status {
        StatusCode::CONFLICT => Ok(()),
        StatusCode::INSUFFICIENT_STORAGE => Err(STORAGE_FULL.into()),
        StatusCode::UNAUTHORIZED => Err(UPLOAD_DENIED.into()),
        status if status.is_success() => Ok(()),
        _ => Err("Upload refused".into()),
    }
}

async fn send_blob(
    client: &AppBackend,
    access: &Access,
    id: Uuid,
    body: Vec<u8>,
) -> Result<reqwest::StatusCode, String> {
    let client = match client {
        Backend::Relay(client) => client,
        Backend::Cloud(remote) => return put_sealed(remote, access, id, &body).await,
    };

    transfer_gate::pass().await;
    let response = client
        .put(endpoint(access, id)?)
        .bearer_auth(&access.token)
        .timeout(transfer_time(body.len()))
        .body(body)
        .send()
        .await
        .map_err(|_| UPLOAD_FAILED)?;

    transfer_gate::note(response.status());

    Ok(response.status())
}

pub fn processed(app: &AppHandle, space: Uuid, doc: Uuid) {
    if !app.state::<Uploads>().release(doc) {
        return;
    }

    downloads::announce(app);
    start_upload_soon(app, space);
}

pub fn account_markers(account: Uuid) -> String {
    format!("uploaded:{account}:")
}

pub fn sent_prefix(account: Uuid, space: Uuid) -> String {
    format!("{}{space}:", account_markers(account))
}

pub fn upload_marker(access: &Access, id: &str) -> String {
    format!("{}{id}", sent_prefix(access.account, access.space))
}

type Parts = BTreeMap<Uuid, Option<Uuid>>;

struct Checked {
    parts: Parts,
    remote: BTreeSet<Uuid>,
}

async fn stored_on_server(
    client: &AppBackend,
    access: &Access,
    wanted: &BTreeSet<Uuid>,
) -> Result<Option<BTreeSet<Uuid>>, String> {
    kladde_sync::engine::remote_blobs(client, access, wanted)
        .await
        .map_err(|e| match e {
            kladde_sync::Error::Auth => UPLOAD_DENIED.into(),
            _ => UPLOAD_CHECK_FAILED.into(),
        })
}

async fn checked_parts(
    app: &AppHandle,
    vault: &Vault,
    client: &AppBackend,
    access: &Access,
) -> Result<Option<Checked>, String> {
    let parts = stored_parts(app, vault, access)?;
    let wanted = parts.keys().copied().collect();
    let remote = stored_on_server(client, access, &wanted).await?;

    Ok(remote.map(|remote| Checked { parts, remote }))
}

fn stored_parts(app: &AppHandle, vault: &Vault, access: &Access) -> Result<Parts, String> {
    let prefix = format!("asset:{}:", access.space);
    let mut parts: Parts = vault
        .access(app, |store| store.parts_in(access.space))?
        .into_iter()
        .map(|(part, doc)| (part, Some(doc)))
        .collect();

    let legacy = vault.access(app, |store| store.state_keys(&prefix))?;

    for part in legacy
        .iter()
        .filter_map(|key| key.strip_prefix(&prefix)?.parse::<Uuid>().ok())
    {
        parts.entry(part).or_insert(None);
    }

    Ok(parts)
}

fn unsent_uploads(app: &AppHandle, vault: &Vault, access: &Access) -> Result<Waiting, String> {
    let sent = upload_marker(access, "");
    let legacy_prefix = format!("asset:{}:", access.space);
    let (parts, legacy) = vault.access(app, |store| {
        Ok((
            store.unsent_parts(access.space, &sent)?,
            store.state_keys(&legacy_prefix)?,
        ))
    })?;
    let mut waiting: Waiting = parts
        .into_iter()
        .map(|(part, doc)| (part, Some(doc)))
        .collect();

    for part in legacy
        .iter()
        .filter_map(|key| key.strip_prefix(&legacy_prefix)?.parse::<Uuid>().ok())
    {
        let marker = upload_marker(access, &part.to_string());

        if !vault.access(app, |store| store.has_state(&marker))? {
            waiting.push((part, None));
        }
    }

    Ok(waiting)
}

fn waiting_uploads(
    app: &AppHandle,
    vault: &Vault,
    access: &Access,
    checked: Option<Checked>,
) -> Result<Vec<(Uuid, Option<Uuid>)>, String> {
    let Some(Checked { parts, remote }) = checked else {
        return unsent_uploads(app, vault, access);
    };

    let mut waiting = Vec::new();

    for (part, doc) in parts {
        if !is_uploaded(app, vault, access, (part, doc), Some(&remote))? {
            waiting.push((part, doc));
        }
    }

    Ok(waiting)
}

pub(super) fn lost_and_dropped(
    noted: bool,
    stored: bool,
    still_named: impl FnOnce() -> bool,
) -> bool {
    noted && !stored && !still_named()
}

fn is_uploaded(
    app: &AppHandle,
    vault: &Vault,
    access: &Access,
    (part, doc): (Uuid, Option<Uuid>),
    remote: Option<&BTreeSet<Uuid>>,
) -> Result<bool, String> {
    let marker = upload_marker(access, &part.to_string());
    let noted = vault.access(app, |store| store.state(&marker))?.is_some();
    let Some(remote) = remote else {
        return Ok(noted);
    };

    let stored = remote.contains(&part);
    let still_named = || {
        doc.is_none_or(|doc| {
            vault
                .access(app, |store| store.may_reupload(doc, part))
                .unwrap_or(true)
        })
    };

    if lost_and_dropped(noted, stored, still_named) {
        return Ok(true);
    }

    if stored != noted {
        vault.access(app, |store| {
            if stored {
                store.set_state(&marker, &[1])
            } else {
                store.clear_state(&marker)
            }
        })?;
    }

    Ok(stored)
}

async fn upload_one(
    job: &Job<'_>,
    vault: &Vault,
    access: &Access,
    part: Uuid,
) -> Result<Sent, String> {
    let app = job.app;
    let Some(local) = read_local(app, vault, access.space, part)? else {
        return Ok(Sent::Skipped);
    };

    if local.id != part {
        return Err(INVALID_LOCAL_FILE.into());
    }

    if vault.access(app, |store| store.upload_stopped(local.doc))? {
        return Ok(Sent::Skipped);
    }

    let body = job
        .uploads
        .while_leased(&job.lease, || seal_for_upload(access, &local))?;
    let watched = Watched::existing(Direction::Up, part);
    let status = match &job.client {
        Backend::Relay(client) => {
            let url = endpoint(access, part)?;

            send_part(client, url, &access.token, body, &watched).await?
        }
        Backend::Cloud(remote) => put_sealed(remote, access, part, &body).await?,
    };

    check_upload_status(&job.client, access, &local, status).await?;
    watched.finish();

    if !note_sent(app, vault, access, &local)? {
        crate::sync::drive_sync::changed_locally(access.space);

        return Ok(Sent::Skipped);
    }

    crate::drive::finder::changed(access.space);

    Ok(Sent::Marked)
}

fn note_sent(
    app: &AppHandle,
    vault: &Vault,
    access: &Access,
    local: &Local,
) -> Result<bool, String> {
    let marker = upload_marker(access, &local.id.to_string());

    vault.access(app, |store| {
        let kept = store.keep_sent(access.space, local.doc, local.id)?;

        if kept {
            store.set_state(&marker, &[1])?;
        }

        Ok(kept)
    })
}

async fn check_upload_status(
    client: &AppBackend,
    access: &Access,
    local: &Local,
    status: reqwest::StatusCode,
) -> Result<(), String> {
    use reqwest::StatusCode;

    if status.is_success() {
        return Ok(());
    }

    match status {
        StatusCode::CONFLICT => {
            let existing = fetch_blob(client, access, local.id, local.doc).await?;

            if existing.key != local.key || existing.file != local.file {
                return Err(BLOB_CONFLICT.into());
            }

            Ok(())
        }
        StatusCode::INSUFFICIENT_STORAGE => Err(STORAGE_FULL.into()),
        StatusCode::UNAUTHORIZED => Err(UPLOAD_DENIED.into()),
        StatusCode::TOO_MANY_REQUESTS | StatusCode::REQUEST_TIMEOUT => Err(UPLOAD_FAILED.into()),
        status if status.is_client_error() => Err(UPLOAD_REFUSED.into()),
        _ => Err(UPLOAD_FAILED.into()),
    }
}

pub fn load_pause(app: &AppHandle) {
    let vault = app.state::<Vault>();
    let paused = vault.access(app, |store| store.has_state(PAUSED_KEY));

    transfers::set_paused(paused.unwrap_or(false));
}

#[tauri::command(async)]
pub fn retry_transfers(app: AppHandle) {
    resume(&app);
    downloads::retry_deferred(&app);

    for space in transfers::troubled_spaces() {
        announce(&app, space, None);
        start_upload(&app, space);
    }
}

#[tauri::command(async)]
pub fn pause_transfers(app: AppHandle, vault: State<Vault>) -> Result<(), String> {
    vault.access(&app, |store| store.set_state(PAUSED_KEY, PAUSED_MARK))?;
    transfers::set_paused(true);
    background_uploads::cancel();

    app.state::<Uploads>().interrupt()
}

#[tauri::command(async)]
pub fn resume_transfers(app: AppHandle, vault: State<Vault>) -> Result<(), String> {
    vault.access(&app, |store| store.clear_state(PAUSED_KEY))?;
    transfers::set_paused(false);
    restart(&app);
    downloads::wake();
    crate::sync::live_watch::wake(&app);

    Ok(())
}

#[cfg(test)]
mod tests;
