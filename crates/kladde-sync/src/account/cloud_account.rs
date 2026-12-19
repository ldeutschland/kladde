use super::{
    access::{Access, Ring, extend_keyset},
    credentials::unlock_ring,
    fresh_keys::Fresh,
    space_keys::{SpaceKeys, new_space, open_space},
};

use crate::{
    Error,
    cloud::{
        CloudDb, CloudRemote,
        account_zone::{self, AccountRecord},
    },
};

use ed25519_dalek::SigningKey;
use kladde_crypto::{
    self as c, Key, Purpose,
    password::{self, Cost},
};

use kladde_protocol::{
    account::AccountBundle,
    compat::{self, NOTEBOOK_FORMAT},
    decode, encode,
};

use uuid::Uuid;
use zeroize::Zeroizing;

pub const CLOUD_KSF: u8 = 2;

const BUNDLE_VERSION: u8 = 1;

const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 12..=1024;

fn check_password(password: &str) -> Result<(), Error> {
    match PASSWORD_LENGTH.contains(&password.len()) {
        true => Ok(()),
        false => Err(Error::Auth),
    }
}

fn check_cloud_bundle(bundle: &AccountBundle) -> Result<(), Error> {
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
    };

    account_zone::create_account_record(remote.shared(), &record).await?;
    account_zone::save_space(remote.shared(), space, None, NOTEBOOK_FORMAT).await?;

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
) -> Result<SpaceKeys, Error> {
    let created = new_space(access, space)?;

    account_zone::save_space(remote.shared(), space, Some(&created.wrapped), format).await?;

    Ok((
        space,
        open_space(&access.master, &access.identity, space, &created.wrapped)?,
    ))
}

pub struct CloudSpace {
    pub space: Uuid,
    pub keys: Option<SpaceKeys>,
    pub format: u8,
}

pub async fn cloud_spaces<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
) -> Result<Vec<CloudSpace>, Error> {
    let removed = account_zone::removed_spaces(remote.shared()).await?;
    let mut spaces = Vec::new();

    for entry in account_zone::spaces(remote.shared()).await? {
        if removed.contains(&entry.space) || entry.format > compat::FORMAT {
            continue;
        }

        let keys = entry
            .keys
            .map(|raw| open_space(&access.master, &access.identity, entry.space, &raw))
            .transpose()?
            .map(|set| (entry.space, set));

        spaces.push(CloudSpace {
            space: entry.space,
            keys,
            format: entry.format,
        });
    }

    Ok(spaces)
}
