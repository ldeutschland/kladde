use super::{
    access::{Access, Ring, extend_keyset},
    cloud_rotation::repaired_space,
    credentials::unlock_ring,
    fresh_keys::Fresh,
    space_keys::{new_space, open_space},
};

use crate::{
    Error,
    cloud::{
        CloudDb, CloudRemote,
        account_zone::{self, AccountRecord},
        names::ACCOUNT_ZONE,
    },
};

use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use kladde_crypto::{
    self as c, Key, Purpose,
    password::{self, Cost},
};

use kladde_protocol::{
    Certificate,
    account::{AccountBundle, remove_space_message},
    compat::{self, NOTEBOOK_FORMAT},
    decode, encode,
};

use std::collections::BTreeSet;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const CLOUD_KSF: u8 = 2;

const BUNDLE_VERSION: u8 = 1;

const ERASE_PASSES: usize = 2;

const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 12..=1024;

pub(super) fn check_password(password: &str) -> Result<(), Error> {
    match PASSWORD_LENGTH.contains(&password.len()) {
        true => Ok(()),
        false => Err(Error::Auth),
    }
}

pub(super) fn check_cloud_bundle(bundle: &AccountBundle) -> Result<(), Error> {
    match bundle.version == BUNDLE_VERSION && bundle.ksf == CLOUD_KSF {
        true => Ok(()),
        false => Err(Error::Auth),
    }
}

pub async fn has_cloud_account<D: CloudDb>(remote: &CloudRemote<D>) -> Result<bool, Error> {
    Ok(account_zone::account_record(remote.shared())
        .await?
        .is_some())
}

pub async fn create_cloud_account<D: CloudDb>(
    remote: &CloudRemote<D>,
    password: &str,
    recovery: &Key,
    space: Uuid,
) -> Result<Access, Error> {
    check_password(password)?;
    let account = Uuid::new_v4();
    let fresh = Fresh::new();
    let workspace = extend_keyset(&[], &fresh.public())?;
    let salt = password::salt();
    let stretched = password::stretch(password.as_bytes(), &salt, Cost::STANDARD)?;
    let ring = fresh.cloud_ring(stretched.as_ref(), recovery, account, space, &workspace)?;
    let mut bundle = fresh.bundle(account, space, recovery, &ring)?;

    bundle.ksf = CLOUD_KSF;
    let record = AccountRecord {
        bundle: encode(&bundle)?,
        salt,
        cost: encode(&Cost::STANDARD)?,
        retired: Vec::new(),
        tag: None,
    };

    account_zone::create_account_record(remote.shared(), &record, space, NOTEBOOK_FORMAT).await?;

    join_cloud_account(remote, password, None).await
}

async fn stored_account<D: CloudDb>(
    remote: &CloudRemote<D>,
) -> Result<(AccountRecord, AccountBundle), Error> {
    let record = account_zone::account_record(remote.shared())
        .await?
        .ok_or(Error::Denied)?;
    let bundle: AccountBundle = decode(&record.bundle)?;

    check_cloud_bundle(&bundle)?;

    Ok((record, bundle))
}

pub async fn join_cloud_account<D: CloudDb>(
    remote: &CloudRemote<D>,
    password: &str,
    previous: Option<&Access>,
) -> Result<Access, Error> {
    let (bundle, master) = unlocked_master(remote, password).await?;

    enroll_device(remote, &bundle, &master, previous).await
}

pub async fn recover_cloud_account<D: CloudDb>(
    remote: &CloudRemote<D>,
    recovery: &Key,
    previous: Option<&Access>,
) -> Result<Access, Error> {
    let (_, bundle) = stored_account(remote).await?;
    let ring: Ring = decode(&bundle.keys)?;
    let master = c::unwrap(
        recovery.as_ref(),
        bundle.account,
        Purpose::Recovery,
        &ring.recovery,
    )
    .map_err(|_| Error::Auth)?;

    enroll_device(remote, &bundle, &master, previous).await
}

fn reused_device(previous: Option<&Access>, bundle: &AccountBundle) -> (Uuid, Key) {
    previous
        .filter(|p| p.account == bundle.account && p.identity == bundle.identity)
        .map(|p| (p.cert.device, Zeroizing::new(p.device_key)))
        .unwrap_or_else(|| (Uuid::new_v4(), c::key()))
}

async fn enroll_device<D: CloudDb>(
    remote: &CloudRemote<D>,
    bundle: &AccountBundle,
    master: &[u8],
    previous: Option<&Access>,
) -> Result<Access, Error> {
    let (identity, workspace) = unlock_ring(bundle, master)?;
    let kept = previous.filter(|p| p.account == bundle.account);

    if kept.is_some_and(|p| !workspace.starts_with(&p.workspace)) {
        return Err(Error::Conflict);
    }

    let (device, seed) = reused_device(previous, bundle);
    let signer = SigningKey::from_bytes(&seed);
    let cert = c::certify(
        &identity,
        bundle.account,
        device,
        signer.verifying_key().to_bytes(),
    )?;

    account_zone::enroll(remote.shared(), &cert, compat::FORMAT).await?;

    Ok(Access {
        origin: String::new(),
        username: String::new(),
        token: String::new(),
        account: bundle.account,
        space: bundle.space,
        master: master.try_into().map_err(|_| Error::Auth)?,
        workspace: workspace.to_vec(),
        identity: bundle.identity,
        device_key: *seed,
        cert,
    })
}

pub async fn link_cloud_space<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
    space: Uuid,
    format: u8,
) -> Result<(), Error> {
    let created = new_space(access, space)?;

    account_zone::save_space(remote.shared(), space, &created.wrapped, format)
        .await
        .map_err(|error| match error {
            Error::Stale => Error::Denied,
            other => other,
        })
}

pub type CloudSpaceList = Vec<(Uuid, Option<Vec<u8>>)>;

pub type KnownKeyset = (Uuid, Zeroizing<Vec<u8>>);

fn known_keyset(known: &[KnownKeyset], space: Uuid) -> Option<&[u8]> {
    known
        .iter()
        .find(|(listed, _)| *listed == space)
        .map(|(_, set)| set.as_slice())
}

async fn current_keys<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
    space: Uuid,
    raw: Vec<u8>,
    known: Option<&[u8]>,
) -> Result<Vec<u8>, Error> {
    let raw = match open_space(&access.master, &access.identity, space, &raw) {
        Ok(_) => raw,
        Err(_) => repaired_space(remote, access, space, &raw, known).await?,
    };

    let set = open_space(&access.master, &access.identity, space, &raw)?;

    match known.is_none_or(|known| set.starts_with(known)) {
        true => Ok(raw),
        false => Err(Error::Unreadable),
    }
}

pub async fn cloud_space_list<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
    known: &[KnownKeyset],
) -> Result<CloudSpaceList, Error> {
    let listed = cloud_space_entries(remote, access.account, &access.identity).await?;
    let mut checked = Vec::with_capacity(listed.len());

    for (space, keys) in listed {
        let Some(raw) = keys else {
            checked.push((space, None));
            continue;
        };

        let known = known_keyset(known, space);

        match current_keys(remote, access, space, raw, known).await {
            Ok(raw) => checked.push((space, Some(raw))),
            Err(Error::Unreadable) if known.is_none() => {}
            Err(error) => return Err(error),
        }
    }

    Ok(checked)
}

fn proves_removal(
    identity: &VerifyingKey,
    account: Uuid,
    cert: &Certificate,
    removal: &account_zone::Removal,
) -> bool {
    let (Ok(key), Ok(message)) = (
        c::device_key(identity, account, cert),
        remove_space_message(account, removal.space),
    ) else {
        return false;
    };

    Signature::from_slice(&removal.proof)
        .is_ok_and(|signature| key.verify_strict(&message, &signature).is_ok())
}

async fn verified_removals<D: CloudDb>(
    remote: &CloudRemote<D>,
    account: Uuid,
    identity: &[u8; 32],
) -> Result<BTreeSet<Uuid>, Error> {
    let Ok(identity) = VerifyingKey::from_bytes(identity) else {
        return Ok(BTreeSet::new());
    };

    let mut removed = BTreeSet::new();

    for removal in account_zone::removals(remote.shared()).await? {
        let Ok(cert) = account_zone::certificate(remote.shared(), removal.device).await else {
            continue;
        };

        if proves_removal(&identity, account, &cert, &removal) {
            removed.insert(removal.space);
        }
    }

    Ok(removed)
}

pub(super) async fn cloud_space_entries<D: CloudDb>(
    remote: &CloudRemote<D>,
    account: Uuid,
    identity: &[u8; 32],
) -> Result<CloudSpaceList, Error> {
    let removed = verified_removals(remote, account, identity).await?;

    Ok(account_zone::spaces(remote.shared())
        .await?
        .into_iter()
        .filter(|entry| !removed.contains(&entry.space) && entry.format <= compat::FORMAT)
        .map(|entry| (entry.space, entry.keys))
        .collect())
}

pub async fn cloud_devices<D: CloudDb>(remote: &CloudRemote<D>) -> Result<Vec<Uuid>, Error> {
    Ok(account_zone::devices(remote.shared())
        .await?
        .into_iter()
        .filter(|entry| !entry.revoked)
        .map(|entry| entry.cert.device)
        .collect())
}

async fn unlocked_master<D: CloudDb>(
    remote: &CloudRemote<D>,
    password: &str,
) -> Result<(AccountBundle, Zeroizing<Vec<u8>>), Error> {
    check_password(password)?;
    let (record, bundle) = stored_account(remote).await?;
    let cost: Cost = decode(&record.cost)?;
    let stretched = password::stretch(password.as_bytes(), &record.salt, cost)?;
    let ring: Ring = decode(&bundle.keys)?;
    let master = c::unwrap(
        stretched.as_ref(),
        bundle.account,
        Purpose::CloudPassword,
        &ring.password,
    )
    .map_err(|_| Error::Auth)?;

    Ok((bundle, master))
}

pub async fn erase_cloud_account<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
    password: &str,
) -> Result<(), Error> {
    let (bundle, _) = unlocked_master(remote, password).await?;

    if bundle.account != access.account {
        return Err(Error::Auth);
    }

    for _ in 0..ERASE_PASSES {
        drop_data_zones(remote).await?;
    }

    remote.shared().drop_zone(ACCOUNT_ZONE).await
}

async fn drop_data_zones<D: CloudDb>(remote: &CloudRemote<D>) -> Result<(), Error> {
    let zones = remote.shared().zone_names().await?;

    for zone in zones.iter().filter(|zone| *zone != ACCOUNT_ZONE) {
        remote.shared().drop_zone(zone).await?;
    }

    Ok(())
}
