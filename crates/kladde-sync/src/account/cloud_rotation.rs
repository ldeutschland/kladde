use super::{
    access::{Access, Ring, extend_keyset, keyset},
    cloud_account::{CLOUD_KSF, check_cloud_bundle, check_password},
    credentials::unlock_ring,
    fresh_keys::Fresh,
};

use crate::{
    Error,
    closing_lists::{current_devices, rotation_heads},
    cloud::{
        CloudDb, CloudRemote, Scope,
        account_zone::{self, AccountRecord, Rewrapped},
        closings, rotation,
    },
};

use ed25519_dalek::VerifyingKey;
use kladde_crypto::{
    self as c, Key, Purpose, Wrapped,
    password::{self, Cost},
};

use kladde_protocol::{Certificate, account::AccountBundle, decode, encode};
use uuid::Uuid;
use zeroize::Zeroizing;

const MAX_RETIRED: usize = 64;

pub enum CloudProof<'a> {
    Password(&'a str),
    Recovery(&'a Key),
}

struct Opened {
    space: Uuid,
    raw: Vec<u8>,
    set: Zeroizing<Vec<u8>>,
}

fn authorized_master(
    record: &AccountRecord,
    bundle: &AccountBundle,
    proof: CloudProof<'_>,
) -> Result<Zeroizing<Vec<u8>>, Error> {
    let ring: Ring = decode(&bundle.keys)?;
    let (input, purpose, wrapped) = match proof {
        CloudProof::Password(old) => {
            check_password(old)?;
            let cost: Cost = decode(&record.cost)?;
            let stretched = password::stretch(old.as_bytes(), &record.salt, cost)?;

            (stretched, Purpose::CloudPassword, ring.password)
        }
        CloudProof::Recovery(recovery) => (recovery.clone(), Purpose::Recovery, ring.recovery),
    };

    c::unwrap(input.as_ref(), bundle.account, purpose, &wrapped).map_err(|_| Error::Auth)
}

pub fn retired_masters(
    record: &AccountRecord,
    account: Uuid,
    master: &[u8],
) -> Result<Vec<Zeroizing<Vec<u8>>>, Error> {
    if record.retired.is_empty() {
        return Ok(Vec::new());
    }

    let wrapped: Vec<Wrapped> = decode(&record.retired)?;

    wrapped
        .iter()
        .map(|old| Ok(c::unwrap(master, account, Purpose::Retired, old)?))
        .collect()
}

fn open_raw(masters: &[&[u8]], space: Uuid, raw: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let wrapped: Wrapped = decode(raw)?;

    masters
        .iter()
        .find_map(|master| c::unwrap(master, space, Purpose::Workspace, &wrapped).ok())
        .ok_or(Error::Unreadable)
}

async fn open_spaces<D: CloudDb>(
    remote: &CloudRemote<D>,
    bundle: &AccountBundle,
    identity: &VerifyingKey,
    masters: &[&[u8]],
) -> Result<Vec<Opened>, Error> {
    let listed =
        super::cloud_account::cloud_space_entries(remote, bundle.account, &identity.to_bytes())
            .await?;
    let mut opened = Vec::with_capacity(listed.len());

    for (space, raw) in listed {
        let Some(raw) = raw else {
            continue;
        };

        if let Ok(set) = open_raw(masters, space, &raw) {
            opened.push(Opened { space, raw, set });
        }
    }

    Ok(opened)
}

async fn close_space<D: CloudDb>(
    remote: &CloudRemote<D>,
    fresh: &Fresh,
    old: &VerifyingKey,
    current: &std::collections::BTreeSet<Uuid>,
    account: Uuid,
    space: Uuid,
) -> Result<(), Error> {
    let scope = Scope {
        account,
        space,
        device: Uuid::nil(),
    };

    let relayed = rotation::chain_heads(remote.shared(), &scope).await?;
    let lists = closings::closings(remote.shared(), &scope, &old.to_bytes()).await?;
    let heads = rotation_heads(account, space, old, current, &relayed, &lists)?;
    let closing = fresh.close(account, space, 0, heads)?;
    let signed = (closing.heads.as_slice(), closing.proof.as_slice());

    closings::put_rotation(remote.shared(), &scope, &fresh.public(), signed).await
}

async fn write_closings<D: CloudDb>(
    remote: &CloudRemote<D>,
    fresh: &Fresh,
    old: &VerifyingKey,
    bundle: &AccountBundle,
    opened: &[Opened],
) -> Result<(), Error> {
    let signers: Vec<Certificate> = account_zone::devices(remote.shared())
        .await?
        .into_iter()
        .filter(|entry| !entry.revoked)
        .map(|entry| entry.cert)
        .collect();
    let current = current_devices(old, bundle.account, &signers);
    let spaces = opened.iter().map(|entry| entry.space).chain([bundle.space]);

    for space in spaces {
        close_space(remote, fresh, old, &current, bundle.account, space).await?;
    }

    Ok(())
}

fn retired_list(
    fresh: &Fresh,
    record: &AccountRecord,
    account: Uuid,
    master: &[u8],
) -> Result<Vec<u8>, Error> {
    let older = retired_masters(record, account, master)?;
    let masters = std::iter::once(master).chain(older.iter().map(|old| old.as_slice()));
    let wrapped = masters
        .take(MAX_RETIRED)
        .map(|old| fresh.retire(account, old))
        .collect::<Result<Vec<_>, Error>>()?;

    Ok(encode(&wrapped)?)
}

struct Rotated<'a> {
    fresh: &'a Fresh,
    record: &'a AccountRecord,
    bundle: &'a AccountBundle,
    master: &'a [u8],
    workspace: &'a [u8],
}

fn rotated_record(
    rotated: Rotated<'_>,
    password: &str,
    recovery: &Key,
) -> Result<AccountRecord, Error> {
    let Rotated {
        fresh,
        record,
        bundle,
        master,
        workspace,
    } = rotated;
    let salt = password::salt();
    let stretched = password::stretch(password.as_bytes(), &salt, Cost::STANDARD)?;
    let ring = fresh.cloud_ring(
        stretched.as_ref(),
        recovery,
        bundle.account,
        bundle.space,
        workspace,
    )?;
    let mut next = fresh.bundle(bundle.account, bundle.space, recovery, &ring)?;

    next.ksf = CLOUD_KSF;

    Ok(AccountRecord {
        bundle: encode(&next)?,
        salt,
        cost: encode(&Cost::STANDARD)?,
        retired: retired_list(fresh, record, bundle.account, master)?,
        tag: record.tag.clone(),
    })
}

fn rewrapped(fresh: &Fresh, opened: Vec<Opened>) -> Result<Vec<Rewrapped>, Error> {
    opened
        .into_iter()
        .map(|entry| {
            let (space, next) = fresh.rewrap_space(entry.space, &entry.set)?;

            Ok(Rewrapped {
                space,
                opened: entry.raw,
                next,
            })
        })
        .collect()
}

pub async fn rotate_cloud_keys<D: CloudDb>(
    remote: &CloudRemote<D>,
    proof: CloudProof<'_>,
    password: &str,
    recovery: &Key,
) -> Result<(), Error> {
    check_password(password)?;
    let record = account_zone::account_record(remote.shared())
        .await?
        .ok_or(Error::Denied)?;
    let bundle: AccountBundle = decode(&record.bundle)?;

    check_cloud_bundle(&bundle)?;
    let master = authorized_master(&record, &bundle, proof)?;
    let (identity, primary) = unlock_ring(&bundle, &master)?;
    let older = retired_masters(&record, bundle.account, &master)?;
    let masters: Vec<&[u8]> = std::iter::once(master.as_slice())
        .chain(older.iter().map(|old| old.as_slice()))
        .collect();
    let opened = open_spaces(remote, &bundle, &identity.verifying_key(), &masters).await?;
    let fresh = Fresh::new();
    let workspace = extend_keyset(&primary, &fresh.public())?;

    let rotated = Rotated {
        fresh: &fresh,
        record: &record,
        bundle: &bundle,
        master: &master,
        workspace: &workspace,
    };

    let next = rotated_record(rotated, password, recovery)?;

    write_closings(remote, &fresh, &identity.verifying_key(), &bundle, &opened).await?;
    let spaces = rewrapped(&fresh, opened)?;

    account_zone::replace_account(remote.shared(), &next, &spaces).await?;
    let current = VerifyingKey::from_bytes(&fresh.public()).map_err(|_| Error::Auth)?;
    let _ = account_zone::revoke_uncertified(remote.shared(), bundle.account, &current).await;

    Ok(())
}

pub async fn repaired_space<D: CloudDb>(
    remote: &CloudRemote<D>,
    access: &Access,
    space: Uuid,
    raw: &[u8],
    known: Option<&[u8]>,
) -> Result<Vec<u8>, Error> {
    let known = known.ok_or(Error::Unreadable)?;
    let record = account_zone::account_record(remote.shared())
        .await?
        .ok_or(Error::Denied)?;
    let older = retired_masters(&record, access.account, &access.master)?;
    let masters: Vec<&[u8]> = older.iter().map(|old| old.as_slice()).collect();
    let set = open_raw(&masters, space, raw)?;

    if !set.starts_with(known) {
        return Err(Error::Unreadable);
    }

    let extended = extend_keyset(&set, &access.identity)?;
    let next = encode(&c::wrap(
        &access.master,
        space,
        Purpose::Workspace,
        &extended,
    )?)?;

    if account_zone::swap_space_keys(remote.shared(), space, raw, &next).await? {
        return Ok(next);
    }

    super::cloud_account::cloud_space_entries(remote, access.account, &access.identity)
        .await?
        .into_iter()
        .find(|(listed, _)| *listed == space)
        .and_then(|(_, keys)| keys)
        .filter(|fresh_raw| keyset_opens(access, space, fresh_raw))
        .ok_or(Error::Unreadable)
}

fn keyset_opens(access: &Access, space: Uuid, raw: &[u8]) -> bool {
    let Ok(wrapped) = decode::<Wrapped>(raw) else {
        return false;
    };

    c::unwrap(&access.master, space, Purpose::Workspace, &wrapped)
        .ok()
        .is_some_and(|set| keyset(&set, &access.identity).is_ok())
}
