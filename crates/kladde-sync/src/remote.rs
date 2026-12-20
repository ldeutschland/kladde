use crate::{Error, account::Access};
use kladde_protocol::{
    Client, Server,
    account::{BlobPage, Closing, DeviceClosing, Erasures, SpaceState},
    compat::Hello,
};

use std::future::Future;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Erased {
    Docs,
    Blobs,
}

pub struct Discard<'a> {
    pub owner: Uuid,
    pub ids: &'a [Uuid],
    pub proof: &'a str,
}

pub trait Channel: Send {
    fn send(&mut self, message: &Client) -> impl Future<Output = Result<(), Error>> + Send;

    fn receive(&mut self) -> impl Future<Output = Result<Server, Error>> + Send;
}

pub const PULLS_AT_ONCE: usize = 16;

pub trait Remote: Sync {
    type Channel: Channel;

    fn pulls_at_once(&self) -> usize {
        PULLS_AT_ONCE
    }

    fn hello(&self, access: &Access) -> impl Future<Output = Result<Option<Hello>, Error>> + Send;

    fn device_formats(
        &self,
        access: &Access,
    ) -> impl Future<Output = Result<Vec<(Uuid, u8)>, Error>> + Send;

    fn space_state(
        &self,
        access: &Access,
        after: i64,
    ) -> impl Future<Output = Result<Option<SpaceState>, Error>> + Send;

    fn doc_ids(&self, access: &Access) -> impl Future<Output = Result<Vec<Uuid>, Error>> + Send;

    fn blob_page(
        &self,
        access: &Access,
        after: Option<Uuid>,
    ) -> impl Future<Output = Result<Option<BlobPage<Uuid>>, Error>> + Send;

    fn put_closing(
        &self,
        access: &Access,
        closing: &DeviceClosing,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    fn closings(&self, access: &Access)
    -> impl Future<Output = Result<Vec<Closing>, Error>> + Send;

    fn erase(
        &self,
        access: &Access,
        erased: Erased,
        id: Uuid,
        proof: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    fn erase_many(
        &self,
        access: &Access,
        erasures: &Erasures,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    fn discard(
        &self,
        access: &Access,
        discard: Discard<'_>,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    fn remove_space(
        &self,
        access: &Access,
        space: Uuid,
        proof: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    fn channel(&self, access: &Access)
    -> impl Future<Output = Result<Self::Channel, Error>> + Send;
}
