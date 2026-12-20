use super::Local;
use super::relay_features::{checkpoints_key, is_drive, known_format};
use crate::{Error, Writing, account::Access, remote::Remote};
use kladde_protocol::compat;

pub(super) struct Link<'a, R: Remote> {
    pub(super) access: &'a Access,
    remote: &'a R,
    socket: Option<R::Channel>,
    pub(super) writing: Writing,
}

impl<'a, R: Remote> Link<'a, R> {
    pub(super) fn open(
        local: &impl Local,
        remote: &'a R,
        access: &'a Access,
    ) -> Result<Self, Error> {
        let key = checkpoints_key(access);
        let writing = Writing {
            checkpoints: local.with(|store| store.state(&key))?.is_some(),
            format: match is_drive(local, access)? {
                true => compat::DRIVE_FORMAT,
                false => known_format(local, access)?.min(compat::NOTEBOOK_FORMAT),
            },
        };

        Ok(Self {
            access,
            remote,
            socket: None,
            writing,
        })
    }

    pub(super) async fn socket(&mut self) -> Result<&mut R::Channel, Error> {
        if self.socket.is_none() {
            self.socket = Some(self.remote.channel(self.access).await?);
        }

        self.socket.as_mut().ok_or(Error::Network)
    }

    pub(super) fn reset(&mut self) {
        self.socket = None;
    }

    pub(super) fn pulls_at_once(&self) -> usize {
        self.remote.pulls_at_once()
    }
}
