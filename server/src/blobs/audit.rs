use super::{
    lock_account,
    mirror::account_blobs,
    remove_blob_row,
    storage::{BlobStorage, Volume},
};

use crate::Startup;
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::{PgConnection, PgPool};
use std::{collections::HashMap, io};
use uuid::Uuid;

const OWNED_BLOBS: &str = "SELECT b.id,b.space,b.size FROM blobs b JOIN workspaces w ON w.id=b.space WHERE w.owner=$1 ORDER BY b.id";

#[derive(Debug, Default, PartialEq)]
pub struct Audit {
    pub accounts: u64,
    pub blobs: u64,
    pub missing: u64,
    pub stray: u64,
}

struct Listed {
    id: Uuid,
    space: Uuid,
    size: i64,
}

type Stored = HashMap<Uuid, u64>;

impl Audit {
    pub fn clean(&self) -> bool {
        self.missing == 0 && self.stray == 0
    }
}

async fn stored_files(volume: &Volume, account: Uuid) -> io::Result<Stored> {
    let directory = volume.directory(account);
    let found = tokio::task::spawn_blocking(move || account_blobs(&directory))
        .await
        .map_err(io::Error::other)??;

    Ok(found
        .into_iter()
        .filter_map(|(path, size)| Some((path.file_name()?.to_str()?.parse().ok()?, size)))
        .collect())
}

async fn listed_blobs(tx: &mut PgConnection, account: Uuid) -> Startup<Vec<Listed>> {
    Ok(query(OWNED_BLOBS)
        .bind(account)
        .fetch_all(&mut *tx)
        .await?
        .iter()
        .map(|row| Listed {
            id: row.get(0),
            space: row.get(1),
            size: row.get(2),
        })
        .collect())
}

fn is_stored(stored: &Stored, listed: &Listed) -> bool {
    stored
        .get(&listed.id)
        .is_some_and(|size| i64::try_from(*size) == Ok(listed.size))
}

async fn drop_missing(
    tx: &mut PgConnection,
    volume: &Volume,
    account: Uuid,
    missing: &[&Listed],
) -> Startup<()> {
    for listed in missing {
        remove_blob_row(tx, account, listed.space, listed.id)
            .await
            .map_err(|_| "A listed blob could not be removed")?;
        volume.erase_file(account, listed.id).await?;
    }

    Ok(())
}

async fn check_account(
    pool: &PgPool,
    volume: &Volume,
    account: Uuid,
    repair: bool,
    audit: &mut Audit,
) -> Startup<()> {
    let mut tx = pool.begin().await?;

    lock_account(&mut tx, account)
        .await
        .map_err(|_| "An account could not be locked")?;
    let listed = listed_blobs(&mut tx, account).await?;
    let mut stored = stored_files(volume, account).await?;
    let missing: Vec<&Listed> = listed.iter().filter(|l| !is_stored(&stored, l)).collect();

    for known in &listed {
        stored.remove(&known.id);
    }

    audit.accounts += 1;
    audit.blobs += listed.len() as u64;
    audit.missing += missing.len() as u64;
    audit.stray += stored.len() as u64;

    if repair {
        drop_missing(&mut tx, volume, account, &missing).await?;

        for stray in stored.keys() {
            volume.erase_file(account, *stray).await?;
        }
    }

    tx.commit().await?;

    Ok(())
}

pub async fn check(pool: &PgPool, volume: &Volume, repair: bool) -> Startup<Audit> {
    volume.shelve_loose_blobs().await?;
    let accounts = query("SELECT id FROM accounts ORDER BY id")
        .fetch_all(pool)
        .await?;
    let mut audit = Audit::default();

    for row in &accounts {
        check_account(pool, volume, row.get(0), repair, &mut audit).await?;
    }

    Ok(audit)
}

pub fn audit_line(audit: &Audit, repair: bool) -> String {
    let state = match (audit.clean(), repair) {
        (true, _) => "clean",
        (false, true) => "repaired",
        (false, false) => "differs",
    };

    format!(
        "checked accounts={} blobs={} missing={} stray={} result={state}",
        audit.accounts, audit.blobs, audit.missing, audit.stray
    )
}
