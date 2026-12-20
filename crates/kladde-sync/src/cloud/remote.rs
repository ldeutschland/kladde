use super::Scope;
use super::account_zone::{recent_formats, touch};
use super::blobs::{BlobPut, blob_page, get_blob, put_blob, stored_bytes};
use super::channel::{CloudChannel, PULLS_AT_ONCE};
use super::closings;
use super::db::{CloudDb, Watcher};
use super::deletions;
use super::shared::{Memo, Shared};
use super::state::space_state;
use super::zone_feed::{ChangedSpaces, changed_spaces};
use crate::{
    Error,
    account::Access,
    remote::{Discard, Erased, Remote},
};

use kladde_protocol::{
    account::{BlobPage, Closing, DeviceClosing, Erasures, SpaceState},
    compat::Hello,
};

use std::{path::PathBuf, sync::Arc};
use uuid::Uuid;

pub struct CloudRemote<D: CloudDb> {
    shared: Arc<Shared<D>>,
}

impl<D: CloudDb> Clone for CloudRemote<D> {
    fn clone(&self) -> Self {
        Self {
            shared: self.shared.clone(),
        }
    }
}

impl<D: CloudDb> CloudRemote<D> {
    pub fn new(db: D, memo: impl Memo + 'static, folder: PathBuf) -> Self {
        Self {
            shared: Arc::new(Shared::new(db, Box::new(memo), folder)),
        }
    }

    pub fn shared(&self) -> &Shared<D> {
        &self.shared
    }

    pub fn db(&self) -> &D {
        &self.shared.db
    }

    pub async fn put_blob(&self, access: &Access, id: Uuid, body: &[u8]) -> Result<BlobPut, Error> {
        put_blob(&self.shared, &Scope::of(access), id, body, None).await
    }

    pub async fn put_blob_watched(
        &self,
        access: &Access,
        id: Uuid,
        body: &[u8],
        watcher: Watcher,
    ) -> Result<BlobPut, Error> {
        put_blob(&self.shared, &Scope::of(access), id, body, Some(watcher)).await
    }

    pub async fn get_blob(
        &self,
        access: &Access,
        id: Uuid,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, Error> {
        get_blob(&self.shared, &Scope::of(access), id, limit, None).await
    }

    pub async fn get_blob_watched(
        &self,
        access: &Access,
        id: Uuid,
        limit: usize,
        watcher: Watcher,
    ) -> Result<Option<Vec<u8>>, Error> {
        get_blob(&self.shared, &Scope::of(access), id, limit, Some(watcher)).await
    }

    pub async fn stored_bytes(&self, access: &Access) -> Result<u64, Error> {
        stored_bytes(&self.shared, &Scope::of(access)).await
    }

    pub async fn changed_spaces(&self, token: Option<&[u8]>) -> Result<ChangedSpaces, Error> {
        changed_spaces(&self.shared, token).await
    }
}

impl<D: CloudDb> Remote for CloudRemote<D> {
    type Channel = CloudChannel<D>;

    fn pulls_at_once(&self) -> usize {
        PULLS_AT_ONCE
    }

    async fn hello(&self, _: &Access) -> Result<Option<Hello>, Error> {
        Ok(Some(Hello::relay()))
    }

    async fn device_formats(&self, _: &Access) -> Result<Vec<(Uuid, u8)>, Error> {
        recent_formats(&self.shared).await
    }

    async fn space_state(&self, access: &Access, after: i64) -> Result<Option<SpaceState>, Error> {
        space_state(&self.shared, &Scope::of(access), after)
            .await
            .map(Some)
    }

    async fn doc_ids(&self, access: &Access) -> Result<Vec<Uuid>, Error> {
        let state = space_state(&self.shared, &Scope::of(access), 0).await?;

        Ok(state.docs.into_iter().map(|(doc, _)| doc).collect())
    }

    async fn blob_page(
        &self,
        access: &Access,
        after: Option<Uuid>,
    ) -> Result<Option<BlobPage<Uuid>>, Error> {
        blob_page(&self.shared, &Scope::of(access), after).await
    }

    async fn put_closing(&self, access: &Access, closing: &DeviceClosing) -> Result<(), Error> {
        closings::put_closing(&self.shared, &Scope::of(access), closing).await
    }

    async fn closings(&self, access: &Access) -> Result<Vec<Closing>, Error> {
        closings::closings(&self.shared, &Scope::of(access), &access.identity).await
    }

    async fn erase(
        &self,
        access: &Access,
        erased: Erased,
        id: Uuid,
        proof: &str,
    ) -> Result<(), Error> {
        deletions::erase(&self.shared, &Scope::of(access), erased, id, proof).await
    }

    async fn erase_many(&self, access: &Access, erasures: &Erasures) -> Result<(), Error> {
        deletions::erase_many(&self.shared, &Scope::of(access), erasures).await
    }

    async fn discard(&self, access: &Access, discard: Discard<'_>) -> Result<(), Error> {
        deletions::discard(&self.shared, &Scope::of(access), discard).await
    }

    async fn remove_space(&self, access: &Access, space: Uuid, proof: &str) -> Result<(), Error> {
        deletions::remove_space(&self.shared, &Scope::of(access), space, proof).await
    }

    async fn channel(&self, access: &Access) -> Result<CloudChannel<D>, Error> {
        touch(&self.shared, access).await?;

        Ok(CloudChannel::new(self.shared.clone(), Scope::of(access)))
    }
}
