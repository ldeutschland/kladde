use crate::{
    Error, Socket,
    account::Access,
    cloud::{CloudChannel, CloudDb, CloudRemote},
    remote::{Channel, Discard, Erased, Remote},
};

use kladde_protocol::{
    Client, Server,
    account::{BlobPage, Closing, DeviceClosing, Erasures, SpaceState},
    compat::Hello,
};

use uuid::Uuid;

pub enum Backend<D: CloudDb> {
    Relay(reqwest::Client),
    Cloud(CloudRemote<D>),
}

pub enum BackendChannel<D: CloudDb> {
    Relay(Box<Socket>),
    Cloud(CloudChannel<D>),
}

impl<D: CloudDb> Channel for BackendChannel<D> {
    async fn send(&mut self, message: &Client) -> Result<(), Error> {
        match self {
            Self::Relay(socket) => Channel::send(socket.as_mut(), message).await,
            Self::Cloud(channel) => channel.send(message).await,
        }
    }

    async fn receive(&mut self) -> Result<Server, Error> {
        match self {
            Self::Relay(socket) => Channel::receive(socket.as_mut()).await,
            Self::Cloud(channel) => channel.receive().await,
        }
    }
}

impl<D: CloudDb> Remote for Backend<D> {
    type Channel = BackendChannel<D>;

    fn pulls_at_once(&self) -> usize {
        match self {
            Self::Relay(relay) => relay.pulls_at_once(),
            Self::Cloud(cloud) => cloud.pulls_at_once(),
        }
    }

    async fn hello(&self, access: &Access) -> Result<Option<Hello>, Error> {
        match self {
            Self::Relay(relay) => relay.hello(access).await,
            Self::Cloud(cloud) => cloud.hello(access).await,
        }
    }

    async fn device_formats(&self, access: &Access) -> Result<Vec<(Uuid, u8)>, Error> {
        match self {
            Self::Relay(relay) => relay.device_formats(access).await,
            Self::Cloud(cloud) => cloud.device_formats(access).await,
        }
    }

    async fn space_state(&self, access: &Access, after: i64) -> Result<Option<SpaceState>, Error> {
        match self {
            Self::Relay(relay) => relay.space_state(access, after).await,
            Self::Cloud(cloud) => cloud.space_state(access, after).await,
        }
    }

    async fn doc_ids(&self, access: &Access) -> Result<Vec<Uuid>, Error> {
        match self {
            Self::Relay(relay) => relay.doc_ids(access).await,
            Self::Cloud(cloud) => cloud.doc_ids(access).await,
        }
    }

    async fn blob_page(
        &self,
        access: &Access,
        after: Option<Uuid>,
    ) -> Result<Option<BlobPage<Uuid>>, Error> {
        match self {
            Self::Relay(relay) => relay.blob_page(access, after).await,
            Self::Cloud(cloud) => cloud.blob_page(access, after).await,
        }
    }

    async fn put_closing(&self, access: &Access, closing: &DeviceClosing) -> Result<(), Error> {
        match self {
            Self::Relay(relay) => relay.put_closing(access, closing).await,
            Self::Cloud(cloud) => cloud.put_closing(access, closing).await,
        }
    }

    async fn closings(&self, access: &Access) -> Result<Vec<Closing>, Error> {
        match self {
            Self::Relay(relay) => relay.closings(access).await,
            Self::Cloud(cloud) => cloud.closings(access).await,
        }
    }

    async fn erase(
        &self,
        access: &Access,
        erased: Erased,
        id: Uuid,
        proof: &str,
    ) -> Result<(), Error> {
        match self {
            Self::Relay(relay) => relay.erase(access, erased, id, proof).await,
            Self::Cloud(cloud) => cloud.erase(access, erased, id, proof).await,
        }
    }

    async fn erase_many(&self, access: &Access, erasures: &Erasures) -> Result<(), Error> {
        match self {
            Self::Relay(relay) => relay.erase_many(access, erasures).await,
            Self::Cloud(cloud) => cloud.erase_many(access, erasures).await,
        }
    }

    async fn discard(&self, access: &Access, discard: Discard<'_>) -> Result<(), Error> {
        match self {
            Self::Relay(relay) => relay.discard(access, discard).await,
            Self::Cloud(cloud) => cloud.discard(access, discard).await,
        }
    }

    async fn remove_space(&self, access: &Access, space: Uuid, proof: &str) -> Result<(), Error> {
        match self {
            Self::Relay(relay) => relay.remove_space(access, space, proof).await,
            Self::Cloud(cloud) => cloud.remove_space(access, space, proof).await,
        }
    }

    async fn channel(&self, access: &Access) -> Result<BackendChannel<D>, Error> {
        match self {
            Self::Relay(relay) => Ok(BackendChannel::Relay(Box::new(
                relay.channel(access).await?,
            ))),
            Self::Cloud(cloud) => Ok(BackendChannel::Cloud(cloud.channel(access).await?)),
        }
    }
}
