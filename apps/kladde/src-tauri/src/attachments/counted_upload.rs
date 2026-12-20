use super::{
    transfer_gate,
    transfers::{self, Direction, Watched},
};

use kladde_sync::transfer_time;
use reqwest::{StatusCode, header::CONTENT_LENGTH};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

const STREAM_CHUNK: usize = 64 * 1024;
const BUSY_WAIT_SECONDS: [u64; 4] = [1, 2, 4, 8];
const UPLOAD_FAILED: &str = "Upload failed";

fn counted(body: Arc<[u8]>, part: Uuid) -> reqwest::Body {
    let chunks = (0..body.len()).step_by(STREAM_CHUNK).map(move |start| {
        let end = (start + STREAM_CHUNK).min(body.len());

        transfers::advance(Direction::Up, part, end - start);

        Ok::<_, std::io::Error>(body[start..end].to_vec())
    });

    reqwest::Body::wrap_stream(futures_util::stream::iter(chunks))
}

pub(super) async fn send_counted(
    client: &reqwest::Client,
    url: url::Url,
    token: &str,
    part: Uuid,
    body: &Arc<[u8]>,
) -> Result<StatusCode, String> {
    transfer_gate::pass().await;
    let response = client
        .put(url)
        .bearer_auth(token)
        .timeout(transfer_time(body.len()))
        .header(CONTENT_LENGTH, body.len())
        .body(counted(body.clone(), part))
        .send()
        .await
        .map_err(|_| UPLOAD_FAILED)?;

    transfer_gate::note(response.status());

    Ok(response.status())
}

fn is_busy(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE
    )
}

pub(super) async fn send_part(
    client: &reqwest::Client,
    url: url::Url,
    token: &str,
    body: Vec<u8>,
    watched: &Watched,
) -> Result<StatusCode, String> {
    let body: Arc<[u8]> = body.into();
    let part = watched.part();

    for wait in BUSY_WAIT_SECONDS {
        let status = send_counted(client, url.clone(), token, part, &body).await?;

        if !is_busy(status) {
            return Ok(status);
        }

        watched.restart();
        tokio::time::sleep(Duration::from_secs(wait)).await;
    }

    send_counted(client, url, token, part, &body).await
}

#[cfg(test)]
mod tests;
