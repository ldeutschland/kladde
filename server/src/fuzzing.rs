use crate::Fault;
use axum::http::{HeaderMap, StatusCode};
use kladde_protocol::compat::{Peer, Refusal};
use uuid::Uuid;

fn status<T>(result: crate::Result<T>) -> Result<T, StatusCode> {
    result.map_err(|Fault(status)| status)
}

pub fn token_hash(headers: &HeaderMap) -> Result<[u8; 32], StatusCode> {
    status(crate::token_hash(headers))
}

pub fn peer_of(headers: &HeaderMap) -> Result<Peer, Refusal> {
    crate::compat::peer_of(headers)
}

pub fn text<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, Refusal> {
    crate::compat::text(headers, name)
}

pub fn forwarded_client(headers: &HeaderMap) -> Option<String> {
    crate::throttle::forwarded_client(headers)
}

pub fn declared_size(headers: &HeaderMap) -> Result<usize, StatusCode> {
    status(crate::blobs::declared_size(headers))
}

pub fn proof_of(headers: &HeaderMap) -> Result<Vec<u8>, StatusCode> {
    status(crate::auth::checks::proof_of(headers))
}

pub fn check_username(name: &str) -> Result<(), StatusCode> {
    status(crate::auth::checks::check_username(name))
}

pub fn ticket_parts(ticket: &str) -> Result<(Uuid, &str), StatusCode> {
    status(crate::auth::challenges::ticket_parts(ticket))
}
