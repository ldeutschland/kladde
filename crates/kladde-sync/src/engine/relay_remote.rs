use super::relay_requests::{call, fetch_large, require_success, signed_request};
use crate::remote::{Channel, Discard, Erased, Remote};
use crate::{Error, Origin, Socket, account::Access, json_limited};
use kladde_protocol::{
    Client, Server,
    account::{BLOB_PAGE, BlobPage, Closing, DeviceClosing, Erasures, PROOF_HEADER, SpaceState},
    compat::{Hello, Side},
};

use reqwest::{Method, StatusCode};
use uuid::Uuid;

const HELLO_LIMIT: usize = 16_384;

const DEVICES_LIMIT: usize = 262_144;

const STATE_LIMIT: usize = 48_000_000;

const CLOSINGS_LIMIT: usize = 96 * 1024 * 1024;

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum BlobListing {
    Whole(Vec<Uuid>),
    Page(BlobPage<Uuid>),
}

impl Channel for Socket {
    async fn send(&mut self, message: &Client) -> Result<(), Error> {
        Socket::send(self, message).await
    }

    async fn receive(&mut self) -> Result<Server, Error> {
        Socket::receive(self).await
    }
}

fn relay_url(access: &Access, path: &str) -> Result<url::Url, Error> {
    Origin::parse(&access.origin)?
        .0
        .join(path)
        .map_err(|_| Error::Url)
}

fn erased_path(access: &Access, erased: Erased, id: Uuid) -> String {
    let kind = match erased {
        Erased::Docs => "docs",
        Erased::Blobs => "blobs",
    };

    format!("v1/spaces/{}/{kind}/{id}", access.space)
}

fn whole_page(listing: BlobListing) -> BlobPage<Uuid> {
    match listing {
        BlobListing::Page(page) => page,
        BlobListing::Whole(blobs) => BlobPage { blobs, next: None },
    }
}

fn is_missing(response: &reqwest::Response) -> bool {
    response.status() == StatusCode::NOT_FOUND
}

impl Remote for reqwest::Client {
    type Channel = Socket;

    async fn hello(&self, access: &Access) -> Result<Option<Hello>, Error> {
        let url = relay_url(access, "v1/hello")?;
        let response = self.get(url).send().await.map_err(|_| Error::Network)?;

        if is_missing(&response) {
            return Ok(None);
        }

        Ok(Some(
            json_limited(require_success(response)?, HELLO_LIMIT).await?,
        ))
    }

    async fn device_formats(&self, access: &Access) -> Result<Vec<(Uuid, u8)>, Error> {
        let response = call(self, access, Method::GET, "v1/devices/formats").await?;

        json_limited(response, DEVICES_LIMIT).await
    }

    async fn space_state(&self, access: &Access, after: i64) -> Result<Option<SpaceState>, Error> {
        let path = format!("v1/spaces/{}/state?after={after}", access.space);
        let response = fetch_large(self, access, &path, STATE_LIMIT).await?;

        if is_missing(&response) {
            return Ok(None);
        }

        Ok(Some(
            json_limited(require_success(response)?, STATE_LIMIT).await?,
        ))
    }

    async fn doc_ids(&self, access: &Access) -> Result<Vec<Uuid>, Error> {
        let path = format!("v1/spaces/{}/docs", access.space);

        let response = fetch_large(self, access, &path, STATE_LIMIT).await?;

        json_limited(require_success(response)?, STATE_LIMIT).await
    }

    async fn blob_page(
        &self,
        access: &Access,
        after: Option<Uuid>,
    ) -> Result<Option<BlobPage<Uuid>>, Error> {
        let from = after.map_or(String::new(), |id| format!("&after={id}"));
        let path = format!("v1/spaces/{}/blobs?limit={BLOB_PAGE}{from}", access.space);
        let response = fetch_large(self, access, &path, STATE_LIMIT).await?;

        if is_missing(&response) {
            return Ok(None);
        }

        let listing = json_limited(require_success(response)?, STATE_LIMIT).await?;

        Ok(Some(whole_page(listing)))
    }

    async fn put_closing(&self, access: &Access, closing: &DeviceClosing) -> Result<(), Error> {
        let url = relay_url(access, &format!("v1/spaces/{}/closing", access.space))?;
        let response = self
            .put(url)
            .bearer_auth(&access.token)
            .json(closing)
            .send()
            .await
            .map_err(|_| Error::Network)?;

        require_success(response).map(drop)
    }

    async fn closings(&self, access: &Access) -> Result<Vec<Closing>, Error> {
        let path = format!("v1/spaces/{}/closings", access.space);
        let reply = fetch_large(self, access, &path, CLOSINGS_LIMIT).await?;

        json_limited(require_success(reply)?, CLOSINGS_LIMIT).await
    }

    async fn erase(
        &self,
        access: &Access,
        erased: Erased,
        id: Uuid,
        proof: &str,
    ) -> Result<(), Error> {
        let path = erased_path(access, erased, id);
        let response = signed_request(self, access, Method::DELETE, &path, proof).await?;

        require_success(response).map(drop)
    }

    async fn erase_many(&self, access: &Access, erasures: &Erasures) -> Result<(), Error> {
        let url = relay_url(access, &format!("v1/spaces/{}/erasures", access.space))?;
        let reply = self
            .post(url)
            .bearer_auth(&access.token)
            .json(erasures)
            .send()
            .await
            .map_err(|_| Error::Network)?;

        require_success(reply).map(drop)
    }

    async fn discard(&self, access: &Access, discard: Discard<'_>) -> Result<(), Error> {
        let url = relay_url(access, &format!("v1/spaces/{}/discard", access.space))?;
        let body = serde_json::json!({ "owner": discard.owner, "ids": discard.ids });
        let reply = self
            .post(url)
            .bearer_auth(&access.token)
            .header(PROOF_HEADER, discard.proof)
            .json(&body)
            .send()
            .await
            .map_err(|_| Error::Network)?;

        require_success(reply).map(drop)
    }

    async fn remove_space(&self, access: &Access, space: Uuid, proof: &str) -> Result<(), Error> {
        let path = format!("v1/workspaces/{space}");
        let response = signed_request(self, access, Method::DELETE, &path, proof).await?;

        if is_missing(&response) {
            return Err(Error::Outdated(Side::Server));
        }

        require_success(response).map(drop)
    }

    async fn channel(&self, access: &Access) -> Result<Socket, Error> {
        Socket::connect(access).await
    }
}
