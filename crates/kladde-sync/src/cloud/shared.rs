use super::db::{Changes, CloudDb, Failure, Modify, Record, Watcher};
use super::names::{self, ACCOUNT_RECORD, ACCOUNT_ZONE, BUNDLE, bytes, invalid};
use super::{Scope, account_zone::BUNDLE_LIMIT};
use crate::Error;
use kladde_protocol::{self as p, Certificate, account::AccountBundle};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

use uuid::Uuid;

const FETCH_BATCH: usize = 200;

const LONGEST_PAUSE: u64 = 3600;

const MAX_COLLECTED: usize = 1_000_000;

const MAX_PAGES: usize = 10_000;

#[derive(Default)]
pub struct Collected {
    pub changed: Vec<Record>,
    pub token: Vec<u8>,
}

#[derive(Default)]
struct Listed {
    token: Option<Vec<u8>>,
    blobs: BTreeSet<Uuid>,
}

pub trait Memo: Send + Sync {
    fn recall(&self, key: &str) -> Result<Option<Vec<u8>>, Error>;

    fn keep(&self, key: &str, value: &[u8]) -> Result<(), Error>;

    fn forget(&self, key: &str) -> Result<(), Error>;
}

pub struct Shared<D: CloudDb> {
    pub db: D,
    pub memo: Box<dyn Memo>,
    pub folder: PathBuf,
    pub certs: Mutex<HashMap<Uuid, Certificate>>,
    listings: Mutex<HashMap<Uuid, Listed>>,
    zones: Mutex<HashSet<String>>,
    paused: Mutex<Option<Instant>>,
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn error_of(failure: &Failure) -> Error {
    match failure {
        Failure::Full => Error::Full,
        Failure::Busy(_) => Error::Busy,
        Failure::Network => Error::Network,
        Failure::Account => Error::CloudAccount,
        Failure::ZoneDeleted => Error::CloudReset,
        Failure::Expired => Error::Stale,
        Failure::Partial(failures) => worst(failures.values()),
        _ => Error::Denied,
    }
}

fn worst<'a>(failures: impl Iterator<Item = &'a Failure>) -> Error {
    let found: Vec<Error> = failures.map(error_of).collect();
    let rank = |error: &Error| match error {
        Error::Full => 0,
        Error::Busy => 1,
        Error::Network => 2,
        Error::Auth => 3,
        _ => 4,
    };

    found.into_iter().min_by_key(rank).unwrap_or(Error::Denied)
}

fn holds_account(record: &Record, account: Uuid) -> Result<bool, Error> {
    let bundle: AccountBundle = p::decode(bytes(record, BUNDLE, BUNDLE_LIMIT)?)?;

    Ok(bundle.account == account)
}

impl<D: CloudDb> Shared<D> {
    pub fn new(db: D, memo: Box<dyn Memo>, folder: PathBuf) -> Self {
        Self {
            db,
            memo,
            folder,
            certs: Mutex::default(),
            listings: Mutex::default(),
            zones: Mutex::default(),
            paused: Mutex::default(),
        }
    }

    pub fn check_ready(&self) -> Result<(), Error> {
        let mut paused = locked(&self.paused);

        match *paused {
            Some(until) if Instant::now() < until => Err(Error::Busy),
            _ => {
                *paused = None;

                Ok(())
            }
        }
    }

    pub fn lost(&self, failure: Failure) -> Error {
        if let Failure::Busy(seconds) = failure {
            let wait = Duration::from_secs(seconds.clamp(1, LONGEST_PAUSE));
            let mut paused = locked(&self.paused);

            *paused = (*paused).max(Some(Instant::now() + wait));
        }

        error_of(&failure)
    }

    pub async fn fetch(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
    ) -> Result<Vec<Option<Record>>, Error> {
        self.check_ready()?;
        let mut found = Vec::with_capacity(names.len());

        for chunk in names.chunks(FETCH_BATCH) {
            found.extend(self.fetch_chunk(zone, chunk, keys, None).await?);
        }

        Ok(found)
    }

    async fn fetch_chunk(
        &self,
        zone: &str,
        names: &[String],
        keys: Option<&[&'static str]>,
        watcher: Option<Watcher>,
    ) -> Result<Vec<Option<Record>>, Error> {
        let fetched = match watcher {
            Some(watcher) => self.db.fetch_watched(zone, names, keys, watcher).await,
            None => self.db.fetch(zone, names, keys).await,
        };

        let records = match fetched {
            Ok(records) => records,
            Err(Failure::ZoneMissing) => return Ok(names.iter().map(|_| None).collect()),
            Err(failure) => return Err(self.lost(failure)),
        };

        let matching = records.len() == names.len()
            && records
                .iter()
                .zip(names)
                .all(|(record, name)| record.as_ref().is_none_or(|r| r.name == *name));

        match matching {
            true => Ok(records),
            false => Err(invalid()),
        }
    }

    pub async fn fetch_one(
        &self,
        zone: &str,
        name: String,
        keys: Option<&[&'static str]>,
    ) -> Result<Option<Record>, Error> {
        let mut found = self.fetch(zone, &[name], keys).await?;

        Ok(found.pop().flatten())
    }

    pub async fn fetch_one_watched(
        &self,
        zone: &str,
        name: String,
        keys: Option<&[&'static str]>,
        watcher: Watcher,
    ) -> Result<Option<Record>, Error> {
        self.check_ready()?;
        let mut found = self.fetch_chunk(zone, &[name], keys, Some(watcher)).await?;

        Ok(found.pop().flatten())
    }

    pub async fn modify(&self, modify: Modify) -> Result<(), Failure> {
        if self.check_ready().is_err() {
            return Err(Failure::Busy(0));
        }

        let zone = modify.zone.clone();

        self.db
            .modify(modify)
            .await
            .map_err(|failure| self.modify_failed(&zone, failure))
    }

    fn modify_failed(&self, zone: &str, failure: Failure) -> Failure {
        if let Failure::Busy(seconds) = failure {
            self.lost(Failure::Busy(seconds));
        }

        if failure.lacks_zone() {
            self.forget_zone(zone);
        }

        failure
    }

    pub async fn changes(
        &self,
        zone: &str,
        token: Option<&[u8]>,
        keys: &[&'static str],
    ) -> Result<Changes, Failure> {
        if self.check_ready().is_err() {
            return Err(Failure::Busy(0));
        }

        self.db
            .changes(zone, token, keys)
            .await
            .inspect_err(|failure| {
                if let Failure::Busy(seconds) = failure {
                    self.lost(Failure::Busy(*seconds));
                }
            })
    }

    pub async fn collect_changes(
        &self,
        zone: &str,
        from: Option<&[u8]>,
        keys: &[&'static str],
    ) -> Result<Collected, Failure> {
        let mut collected = Collected::default();
        let mut token = from.map(<[u8]>::to_vec);

        for _ in 0..MAX_PAGES {
            let page = self.changes(zone, token.as_deref(), keys).await?;

            if page.more && token.as_deref() == Some(page.token.as_slice()) {
                return Err(Failure::Limit);
            }

            collected.changed.extend(page.changed);
            token = Some(page.token);

            if collected.changed.len() > MAX_COLLECTED {
                return Err(Failure::Limit);
            }

            if !page.more {
                collected.token = token.unwrap_or_default();

                return Ok(collected);
            }
        }

        Err(Failure::Limit)
    }

    pub async fn ensure_account_zone(&self) -> Result<(), Error> {
        self.ensure_zone(ACCOUNT_ZONE).await
    }

    pub async fn ensure_space_zone(&self, zone: &str, scope: &Scope) -> Result<(), Error> {
        if locked(&self.zones).contains(zone) {
            return Ok(());
        }

        let names = [ACCOUNT_RECORD.into(), names::removal(scope.space)];
        let found = self.fetch(ACCOUNT_ZONE, &names, Some(&[BUNDLE])).await?;

        match found.as_slice() {
            [_, Some(_)] => Err(Error::Denied),
            [Some(stored), None] if holds_account(stored, scope.account)? => {
                self.ensure_zone(zone).await
            }
            _ => Err(Error::Auth),
        }
    }

    async fn ensure_zone(&self, zone: &str) -> Result<(), Error> {
        if locked(&self.zones).contains(zone) {
            return Ok(());
        }

        self.check_ready()?;
        self.db
            .create_zone(zone)
            .await
            .map_err(|failure| self.lost(failure))?;
        locked(&self.zones).insert(zone.into());

        Ok(())
    }

    pub async fn drop_zone(&self, zone: &str) -> Result<(), Error> {
        locked(&self.zones).remove(zone);
        self.check_ready()?;

        match self.db.delete_zone(zone).await {
            Ok(()) | Err(Failure::ZoneMissing) => Ok(()),
            Err(failure) => Err(self.lost(failure)),
        }
    }

    pub async fn zone_names(&self) -> Result<Vec<String>, Error> {
        self.check_ready()?;

        self.db.zones().await.map_err(|failure| self.lost(failure))
    }

    pub fn forget_zone(&self, zone: &str) {
        locked(&self.zones).remove(zone);
    }

    pub fn cached_cert(&self, device: Uuid) -> Option<Certificate> {
        locked(&self.certs).get(&device).cloned()
    }

    pub fn cache_cert(&self, cert: Certificate) {
        locked(&self.certs).insert(cert.device, cert);
    }

    pub fn listing_token(&self, space: Uuid) -> Option<Vec<u8>> {
        locked(&self.listings).get(&space)?.token.clone()
    }

    pub fn update_listing(
        &self,
        space: Uuid,
        token: Vec<u8>,
        added: Vec<Uuid>,
        gone: Vec<Uuid>,
    ) -> usize {
        let mut listings = locked(&self.listings);
        let listed = listings.entry(space).or_default();

        listed.blobs.extend(added);
        listed.token = Some(token);

        for id in gone {
            listed.blobs.remove(&id);
        }

        listed.blobs.len()
    }

    pub fn forget_listing(&self, space: Uuid) {
        locked(&self.listings).remove(&space);
    }

    pub fn listing(&self, space: Uuid) -> Option<Vec<Uuid>> {
        let listings = locked(&self.listings);

        Some(listings.get(&space)?.blobs.iter().copied().collect())
    }
}
