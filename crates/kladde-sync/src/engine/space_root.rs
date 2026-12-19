use super::doc_exchange::{collect_items, subscribe};
use super::doc_state_keys::DocKeys;
use crate::remote::Channel;
use crate::{Cursor, Error, account::Access};
use kladde_store::Incoming;

pub async fn space_root(
    socket: &mut impl Channel,
    access: &Access,
) -> Result<Option<(String, String)>, Error> {
    let keys = DocKeys::new(access, access.space);
    let mut cursor = Cursor::default();
    let mut incoming = Incoming::default();
    let mut damaged = false;

    subscribe(socket, access, &keys, &cursor).await?;
    let collected = collect_items(
        socket,
        access,
        &keys,
        &mut cursor,
        &mut incoming,
        &mut damaged,
        &[],
    )
    .await;

    match collected {
        Ok(()) => Ok(incoming.root()),
        Err(Error::Uncovered) => Ok(None),
        Err(e) => Err(e),
    }
}
