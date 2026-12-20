use crate::{
    CONNECT_TIMEOUT, Error, Origin, REPLY_TIMEOUT, account,
    arrivals::{ArrivalStream, Arrivals},
    outdated, transfer_time,
};

use futures_util::{SinkExt, StreamExt};
use kladde_protocol::{
    self as p, Client as Request, Server,
    compat::{self, OUTDATED_HEADER},
};

use std::time::Instant;
use tokio::net::TcpStream;
use tokio_tungstenite::{
    Connector, MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, client::IntoClientRequest, http::Uri},
};

pub(crate) enum Heard {
    Nothing,
    Alive,
    Message(Box<Server>),
}

type Stream = WebSocketStream<MaybeTlsStream<ArrivalStream<TcpStream>>>;

type ClientRequest = tokio_tungstenite::tungstenite::handshake::client::Request;

type TlsBuilder = rustls::ConfigBuilder<rustls::ClientConfig, rustls::WantsVerifier>;

fn sync_request(access: &account::Access) -> Result<(ClientRequest, url::Url), Error> {
    let mut url = Origin::parse(&access.origin)?.0;
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };

    url.set_scheme(scheme).map_err(|_| Error::Url)?;
    url.set_path("v1/sync");
    let mut request = url.as_str().into_client_request().map_err(|_| Error::Url)?;

    request.headers_mut().insert(
        "authorization",
        format!("Bearer {}", access.token)
            .parse()
            .map_err(|_| Error::Auth)?,
    );

    for (name, value) in compat::client_headers() {
        let value = value.parse().map_err(|_| Error::Network)?;

        request.headers_mut().insert(name, value);
    }

    Ok((request, url))
}

fn socket_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(p::MAX_WIRE))
        .max_frame_size(Some(p::MAX_WIRE))
}

fn default_port(scheme: Option<&str>) -> Option<u16> {
    match scheme? {
        "wss" => Some(443),
        "ws" => Some(80),
        _ => None,
    }
}

async fn tcp_to(uri: &Uri) -> Result<TcpStream, Error> {
    let host = uri.host().ok_or(Error::Url)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = uri
        .port_u16()
        .or_else(|| default_port(uri.scheme_str()))
        .ok_or(Error::Url)?;

    TcpStream::connect((host, port))
        .await
        .map_err(|_| Error::Network)
}

fn tls_builder() -> Result<TlsBuilder, Error> {
    rustls::ClientConfig::builder_with_provider(
        rustls::crypto::aws_lc_rs::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .map_err(|_| Error::Network)
}

#[cfg(not(feature = "native-acceptance"))]
fn relay_tls(_: &url::Url) -> Result<rustls::ClientConfig, Error> {
    use rustls_platform_verifier::BuilderVerifierExt;

    Ok(tls_builder()?
        .with_platform_verifier()
        .map_err(|_| Error::Network)?
        .with_no_client_auth())
}

#[cfg(feature = "native-acceptance")]
fn relay_tls(url: &url::Url) -> Result<rustls::ClientConfig, Error> {
    if url.host_str() != Some("127.0.0.1") {
        return Err(Error::Url);
    }

    let mut roots = rustls::RootCertStore::empty();

    roots
        .add(rustls::pki_types::CertificateDer::from(
            include_bytes!(env!("KLADDE_QA_CA")).as_slice(),
        ))
        .map_err(|_| Error::Network)?;

    Ok(tls_builder()?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

fn handshake_error(error: tokio_tungstenite::tungstenite::Error) -> Error {
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) if response.status() == 401 => {
            Error::Auth
        }
        tokio_tungstenite::tungstenite::Error::Http(response) if response.status() == 429 => {
            Error::Busy
        }
        tokio_tungstenite::tungstenite::Error::Http(response) if response.status() == 426 => {
            outdated(
                response
                    .headers()
                    .get(OUTDATED_HEADER)
                    .and_then(|value| value.to_str().ok()),
            )
        }
        _ => Error::Network,
    }
}

pub struct Socket {
    stream: Stream,
    arrivals: Arrivals,
}

impl Socket {
    pub async fn connect(access: &account::Access) -> Result<Self, Error> {
        let (request, url) = sync_request(access)?;
        let tls = relay_tls(&url)?;

        Self::open(request, Some(Connector::Rustls(tls.into()))).await
    }

    pub(crate) async fn open(
        request: impl IntoClientRequest,
        connector: Option<Connector>,
    ) -> Result<Self, Error> {
        let request = request.into_client_request().map_err(|_| Error::Url)?;
        let arrivals = Arrivals::new();
        let noted = arrivals.clone();
        let opening = async move {
            let tcp = tcp_to(request.uri()).await?;
            let watched = ArrivalStream::new(tcp, noted);

            tokio_tungstenite::client_async_tls_with_config(
                request,
                watched,
                Some(socket_config()),
                connector,
            )
            .await
            .map_err(handshake_error)
        };

        let (stream, _) = tokio::time::timeout(CONNECT_TIMEOUT, opening)
            .await
            .map_err(|_| Error::Network)??;

        Ok(Self { stream, arrivals })
    }

    pub async fn send(&mut self, message: &Request) -> Result<(), Error> {
        let packet = p::packet(message)?;
        let limit = transfer_time(packet.len());

        tokio::time::timeout(limit, self.stream.send(Message::Binary(packet.into())))
            .await
            .map_err(|_| Error::Network)?
            .map_err(|_| Error::Network)
    }

    pub(crate) async fn ping(&mut self) -> Result<(), Error> {
        let ping = self.stream.send(Message::Ping(Vec::new().into()));

        tokio::time::timeout(REPLY_TIMEOUT, ping)
            .await
            .map_err(|_| Error::Network)?
            .map_err(|_| Error::Network)
    }

    pub(crate) async fn listen(&mut self, wait: std::time::Duration) -> Result<Heard, Error> {
        let Ok(next) = tokio::time::timeout(wait, self.stream.next()).await else {
            return Ok(Heard::Nothing);
        };

        match next.ok_or(Error::Network)?.map_err(|_| Error::Network)? {
            Message::Binary(b) => Ok(Heard::Message(Box::new(p::unpack(&b)?))),
            Message::Ping(_) | Message::Pong(_) => Ok(Heard::Alive),
            _ => Err(Error::Network),
        }
    }

    pub async fn receive(&mut self) -> Result<Server, Error> {
        let started = Instant::now();

        loop {
            match self.next_message(started).await? {
                Message::Binary(b) => return Ok(p::unpack(&b)?),
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Close(_) => return Err(Error::Network),
                _ => return Err(Error::Conflict),
            }
        }
    }

    async fn next_message(&mut self, started: Instant) -> Result<Message, Error> {
        let mut wait = REPLY_TIMEOUT;

        loop {
            if let Ok(next) = tokio::time::timeout(wait, self.stream.next()).await {
                return next.ok_or(Error::Network)?.map_err(|_| Error::Network);
            }

            let quiet = self.arrivals.quiet_for();

            if quiet >= REPLY_TIMEOUT || started.elapsed() >= transfer_time(p::MAX_WIRE) {
                return Err(Error::Network);
            }

            wait = REPLY_TIMEOUT - quiet;
        }
    }
}
