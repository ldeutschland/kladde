use super::{
    encrypted_files::{read_local, seal_for_upload},
    network, part_files,
    relay_blobs::endpoint,
    transfers,
    uploads::{self, Uploads, upload_marker},
};

use crate::{
    drive::{local_drive, offline::transfer_rules},
    notebook::vault::{self, Vault},
    platform::app_lifecycle::{Hold, away},
    sync::{
        cloudkit::{SwiftCloudDb, submit_detached},
        icloud::uses_icloud,
        stored_account::for_space,
    },
};

use kladde_sync::{
    account::Access,
    cloud::{Record, blob_record, parts_zone},
};

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use tauri::{AppHandle, Manager};
use uuid::Uuid;

const OUTBOX: &str = "upload-outbox";
pub(super) const MAX_STAGED_PARTS: usize = 64;
const NAME_FIELDS: usize = 4;
const PRIVATE_FILE: u32 = 0o600;
const PRIVATE_FOLDER: u32 = 0o700;
const STAGING_FAILED: &str = "Upload could not be prepared";
const FORGOTTEN_AFTER: Duration = Duration::from_secs(2 * 24 * 60 * 60);
const DETACHED_BATCH: usize = 16;

static APP: OnceLock<AppHandle> = OnceLock::new();
static HANDED_OFF: AtomicBool = AtomicBool::new(false);
static STORED_SINCE_HAND_OFF: AtomicBool = AtomicBool::new(false);
static STAGING: Mutex<()> = Mutex::new(());
static RETURNS: AtomicUsize = AtomicUsize::new(0);
static HANDED_TO_ICLOUD: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sent {
    pub space: Uuid,
    pub doc: Uuid,
    pub part: Uuid,
    pub account: Uuid,
}

pub(super) fn task_name(sent: &Sent) -> String {
    format!("{}/{}/{}/{}", sent.space, sent.doc, sent.part, sent.account)
}

pub(super) fn named(name: &str) -> Option<Sent> {
    let ids: Vec<Uuid> = name
        .split('/')
        .map(|field| field.parse().ok())
        .collect::<Option<_>>()?;
    let [space, doc, part, account] = <[Uuid; NAME_FIELDS]>::try_from(ids).ok()?;

    Some(Sent {
        space,
        doc,
        part,
        account,
    })
}

pub(super) fn is_stored(status: i32) -> bool {
    (200..300).contains(&status)
}

pub(super) fn header_lines(token: &str) -> String {
    let mut lines = vec![format!("authorization:Bearer {token}")];

    for (name, value) in kladde_protocol::compat::client_headers() {
        lines.push(format!("{name}:{value}"));
    }

    lines.join("\n")
}

#[cfg(target_os = "ios")]
mod native {
    use std::ffi::{CString, c_char};

    #[cfg(feature = "native-acceptance")]
    const TRUSTED: &[u8] = include_bytes!(env!("KLADDE_QA_CA"));

    #[cfg(not(feature = "native-acceptance"))]
    const TRUSTED: &[u8] = &[];

    unsafe extern "C" {
        fn kladde_uploads_start(
            finished: extern "C" fn(*const c_char, i32),
            anchor: *const u8,
            length: usize,
        );

        fn kladde_uploads_add(
            address: *const c_char,
            headers: *const c_char,
            file: *const c_char,
            name: *const c_char,
            cellular: bool,
            low_data: bool,
        ) -> bool;

        fn kladde_uploads_cancel();

        fn kladde_uploads_running() -> i32;

        fn kladde_uploads_in_background() -> bool;
    }

    pub struct Request<'a> {
        pub address: &'a str,
        pub headers: &'a str,
        pub file: &'a str,
        pub name: &'a str,
        pub cellular: bool,
        pub low_data: bool,
    }

    pub fn start(finished: extern "C" fn(*const c_char, i32)) {
        let anchor = if TRUSTED.is_empty() {
            std::ptr::null()
        } else {
            TRUSTED.as_ptr()
        };

        unsafe { kladde_uploads_start(finished, anchor, TRUSTED.len()) }
    }

    pub fn add(request: &Request<'_>) -> bool {
        let texts =
            [request.address, request.headers, request.file, request.name].map(CString::new);
        let [Ok(address), Ok(headers), Ok(file), Ok(name)] = texts else {
            return false;
        };

        unsafe {
            kladde_uploads_add(
                address.as_ptr(),
                headers.as_ptr(),
                file.as_ptr(),
                name.as_ptr(),
                request.cellular,
                request.low_data,
            )
        }
    }

    pub fn cancel() {
        unsafe { kladde_uploads_cancel() }
    }

    pub fn running() -> i32 {
        unsafe { kladde_uploads_running() }
    }

    pub fn in_background() -> bool {
        unsafe { kladde_uploads_in_background() }
    }
}

#[cfg(not(target_os = "ios"))]
mod native {
    use std::ffi::c_char;

    pub struct Request<'a> {
        pub address: &'a str,
        pub headers: &'a str,
        pub file: &'a str,
        pub name: &'a str,
        pub cellular: bool,
        pub low_data: bool,
    }

    pub fn start(_: extern "C" fn(*const c_char, i32)) {}

    pub fn add(request: &Request<'_>) -> bool {
        let _ = (
            request.address,
            request.headers,
            request.file,
            request.name,
            request.cellular,
            request.low_data,
        );

        false
    }

    pub fn cancel() {}

    pub fn running() -> i32 {
        0
    }

    pub fn in_background() -> bool {
        false
    }
}

pub fn handed_off() -> bool {
    HANDED_OFF.load(Ordering::SeqCst)
}

pub fn cancel() {
    native::cancel();
}

fn gone() -> bool {
    let returned_before = RETURNS.load(Ordering::SeqCst) > 0;

    away() || (!returned_before && native::in_background())
}

#[cfg(target_os = "ios")]
pub fn take_back() {
    RETURNS.fetch_add(1, Ordering::SeqCst);
    reclaim();
}

fn reclaim() {
    HANDED_OFF.store(false, Ordering::SeqCst);
    native::cancel();

    if HANDED_TO_ICLOUD.swap(false, Ordering::SeqCst)
        && let Some(app) = APP.get().cloned()
    {
        take_back_from_icloud(app);
    }
}

fn take_back_from_icloud(app: AppHandle) {
    let returned = std::time::SystemTime::now();

    uploads::verify_all_again(&app);
    tauri::async_runtime::spawn_blocking(move || {
        let _staging = STAGING.lock();

        for body in staged_bodies(&app) {
            if written_before(&body, returned) {
                let _ = fs::remove_file(body);
            }
        }
    });
}

fn written_before(body: &Path, moment: std::time::SystemTime) -> bool {
    fs::metadata(body)
        .and_then(|meta| meta.modified())
        .is_ok_and(|written| written <= moment)
}

#[cfg(target_os = "ios")]
pub async fn leave(app: AppHandle) {
    if super::keeping::active() || !away() {
        return;
    }

    let _ = tauri::async_runtime::spawn_blocking(move || hand_off(&app)).await;
}

fn outbox(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = vault::folder(app)?.join(OUTBOX);

    fs::DirBuilder::new()
        .recursive(true)
        .mode(PRIVATE_FOLDER)
        .create(&folder)
        .map_err(|_| STAGING_FAILED)?;

    Ok(folder)
}

fn write_body(path: &Path, body: &[u8]) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(PRIVATE_FILE)
        .open(path)?;

    file.write_all(body)?;

    file.sync_all()
}

fn staged_bodies(app: &AppHandle) -> Vec<PathBuf> {
    let listed =
        outbox(app).and_then(|folder| fs::read_dir(folder).map_err(|_| STAGING_FAILED.into()));

    listed
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

fn is_forgotten(body: &Path) -> bool {
    let age = fs::metadata(body)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|written| written.elapsed().ok());

    age.is_some_and(|age| age > FORGOTTEN_AFTER)
}

fn sweep(app: &AppHandle) {
    for body in staged_bodies(app) {
        if is_forgotten(&body) {
            let _ = fs::remove_file(body);
        }
    }
}

fn record_sent(app: &AppHandle, sent: &Sent) -> Result<(), String> {
    let vault = app.state::<Vault>();
    let access = for_space(&vault, app, sent.space)?;

    if access.account != sent.account || access.space != sent.space {
        return Ok(());
    }

    if !vault.access(app, |store| {
        store.keep_sent(sent.space, sent.doc, sent.part)
    })? {
        return Ok(());
    }

    vault.access(app, |store| {
        store.set_state(&upload_marker(&access, &sent.part.to_string()), &[1])
    })
}

fn settle(app: &AppHandle, sent: &Sent, status: i32) {
    if is_stored(status) {
        STORED_SINCE_HAND_OFF.store(true, Ordering::SeqCst);
        let _ = record_sent(app, sent);
    }

    if let Ok(folder) = outbox(app) {
        let _ = fs::remove_file(folder.join(sent.part.to_string()));
    }

    if !handed_off() || !staged_bodies(app).is_empty() || native::running() > 0 {
        return;
    }

    if STORED_SINCE_HAND_OFF.load(Ordering::SeqCst) && gone() {
        return hand_off(app);
    }

    HANDED_OFF.store(false, Ordering::SeqCst);
}

extern "C" fn finished(name: *const std::ffi::c_char, status: i32) {
    if name.is_null() {
        return;
    }

    let name = unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy();
    let (Some(sent), Some(app)) = (named(&name), APP.get().cloned()) else {
        return;
    };

    tauri::async_runtime::spawn_blocking(move || {
        let _hold = Hold::new();

        settle(&app, &sent, status);
    });
}

pub fn start(app: &AppHandle) {
    let _ = APP.set(app.clone());

    native::start(finished);
    sweep(app);
}

struct Staging<'a> {
    app: &'a AppHandle,
    vault: &'a Vault,
    access: &'a Access,
    folder: PathBuf,
    headers: String,
    cellular: bool,
    low_data: bool,
}

fn sealed_body(staging: &Staging<'_>, part: Uuid) -> Result<Option<(Uuid, Vec<u8>)>, String> {
    let Staging {
        app, vault, access, ..
    } = *staging;
    let Ok(Some(local)) = read_local(app, vault, access.space, part) else {
        return Ok(None);
    };

    if local.id != part || vault.access(app, |store| store.upload_stopped(local.doc))? {
        return Ok(None);
    }

    let uploads = app.state::<Uploads>();
    let lease = uploads.current_lease().ok_or(STAGING_FAILED)?;
    let body = uploads.while_leased(&lease, || seal_for_upload(access, &local))?;

    Ok(Some((local.doc, body)))
}

struct Prepared {
    part: Uuid,
    doc: Uuid,
    file: PathBuf,
    size: usize,
    hash: [u8; 32],
}

fn prepare(staging: &Staging<'_>, part: Uuid) -> Result<Option<Prepared>, String> {
    let Some((doc, body)) = sealed_body(staging, part)? else {
        return Ok(None);
    };

    let file = staging.folder.join(part.to_string());

    part_files::ensure_room(staging.app, body.len() as u64)?;
    write_body(&file, &body).map_err(|_| STAGING_FAILED)?;

    Ok(Some(Prepared {
        part,
        doc,
        file,
        size: body.len(),
        hash: kladde_crypto::digest(&body),
    }))
}

pub(super) fn next_staged(waiting: BTreeMap<Uuid, Uuid>, stopped: &BTreeSet<Uuid>) -> Vec<Uuid> {
    waiting
        .into_iter()
        .filter(|(_, doc)| !stopped.contains(doc))
        .map(|(part, _)| part)
        .take(MAX_STAGED_PARTS)
        .collect()
}

fn prepare_all(staging: &Staging<'_>, parts: Vec<Uuid>) -> Vec<Prepared> {
    let mut prepared = Vec::new();

    for part in parts {
        match prepare(staging, part) {
            Ok(Some(body)) => prepared.push(body),
            Ok(None) => {}
            Err(_) => break,
        }
    }

    prepared
}

fn enqueue(staging: &Staging<'_>, body: &Prepared) -> bool {
    let access = staging.access;
    let name = task_name(&Sent {
        space: access.space,
        doc: body.doc,
        part: body.part,
        account: access.account,
    });
    let (Ok(address), Some(file)) = (endpoint(access, body.part), body.file.to_str()) else {
        return false;
    };

    native::add(&native::Request {
        address: address.as_str(),
        headers: &staging.headers,
        file,
        name: &name,
        cellular: staging.cellular,
        low_data: staging.low_data,
    })
}

fn stage_waiting(app: &AppHandle, vault: &Vault, space: Uuid) -> Result<usize, String> {
    let access = for_space(vault, app, space)?;

    if access.space != space {
        return Ok(0);
    }

    let sent = upload_marker(&access, "");
    let (parts, rules) = vault.access(app, |store| {
        let waiting = store.unsent_parts(space, &sent)?;
        let stopped = store.stopped_uploads(space)?;

        Ok((next_staged(waiting, &stopped), transfer_rules(store)?))
    })?;
    let icloud = uses_icloud(vault, app)?;

    if icloud && rules.low_data && network::current().constrained {
        return Ok(0);
    }

    let staging = Staging {
        app,
        vault,
        access: &access,
        folder: outbox(app)?,
        headers: header_lines(&access.token),
        cellular: rules.cellular,
        low_data: !rules.low_data,
    };

    let prepared = prepare_all(&staging, parts);

    if icloud {
        return Ok(handed_to_icloud(&staging, &prepared));
    }

    Ok(prepared
        .iter()
        .filter(|body| enqueue(&staging, body))
        .count())
}

fn detached_records(batch: &[Prepared]) -> Vec<Record> {
    batch
        .iter()
        .map(|body| blob_record(body.part, body.size, body.hash, body.file.clone()))
        .collect()
}

fn handed_to_icloud(staging: &Staging<'_>, prepared: &[Prepared]) -> usize {
    let Some(db) = SwiftCloudDb::configured() else {
        return 0;
    };

    let zone = parts_zone(staging.access.space);
    let handed: usize = prepared
        .chunks(DETACHED_BATCH)
        .filter(|batch| submit_detached(&db, &zone, detached_records(batch), staging.cellular))
        .map(<[Prepared]>::len)
        .sum();

    HANDED_TO_ICLOUD.fetch_or(handed > 0, Ordering::SeqCst);

    handed
}

pub fn hand_off(app: &AppHandle) {
    if cfg!(not(target_os = "ios")) || transfers::paused() {
        return;
    }

    let Ok(_staging) = STAGING.try_lock() else {
        return;
    };

    let returns = RETURNS.load(Ordering::SeqCst);

    if !gone() {
        return;
    }

    let vault = app.state::<Vault>();
    let Some(space) = local_drive(app, &vault) else {
        return;
    };

    HANDED_OFF.store(true, Ordering::SeqCst);
    STORED_SINCE_HAND_OFF.store(false, Ordering::SeqCst);
    let _ = app.state::<Uploads>().interrupt();
    let staged = stage_waiting(app, &vault, space).unwrap_or(0);

    HANDED_OFF.store(staged > 0, Ordering::SeqCst);

    if RETURNS.load(Ordering::SeqCst) != returns {
        reclaim();
        uploads::restart(app);
    }
}
