use super::Scope;
use super::db::CloudDb;
use super::history::{Served, serve};
use super::pushes::{Push, push};
use super::shared::Shared;
use crate::{Error, remote::Channel};
use kladde_protocol::{Client, Server};
use std::{collections::VecDeque, sync::Arc};
use uuid::Uuid;

const MAX_QUEUED: usize = 64;

pub struct CloudChannel<D: CloudDb> {
    shared: Arc<Shared<D>>,
    scope: Scope,
    queued: Vec<Client>,
    replies: VecDeque<Server>,
    closed: bool,
}

impl<D: CloudDb> CloudChannel<D> {
    pub fn new(shared: Arc<Shared<D>>, scope: Scope) -> Self {
        Self {
            shared,
            scope,
            queued: Vec::new(),
            replies: VecDeque::new(),
            closed: false,
        }
    }

    fn subscriptions_from(queued: &[Client]) -> (Option<Uuid>, Vec<(Uuid, i64)>) {
        let mut wanted = Vec::new();
        let mut shared_space = None;

        for message in queued {
            let Client::Subscribe {
                space,
                doc,
                last_seq,
                ..
            } = message
            else {
                break;
            };

            if shared_space.is_some_and(|known| known != *space) {
                break;
            }

            shared_space = Some(*space);
            wanted.push((*doc, *last_seq));
        }

        (shared_space, wanted)
    }

    fn scope_in(&self, space: Uuid) -> Scope {
        Scope {
            space,
            ..self.scope
        }
    }

    async fn answer_subscriptions(
        &mut self,
        space: Uuid,
        wanted: &[(Uuid, i64)],
    ) -> Result<bool, Error> {
        let scope = self.scope_in(space);

        for served in serve(&self.shared, &scope, wanted).await? {
            match served {
                Served::Replies(replies) => self.replies.extend(replies),
                Served::Refused => {
                    self.replies.push_back(Server::Conflict);

                    return Ok(false);
                }
            }
        }

        Ok(true)
    }

    async fn answer_push(&self, message: &Client) -> Result<Server, Error> {
        let pushed = match message {
            Client::PushUpdate(envelope) => Push {
                envelope: envelope.clone(),
                snapshot: None,
            },
            Client::PushSnapshot {
                envelope,
                parent,
                covers,
            } => Push {
                envelope: envelope.clone(),
                snapshot: Some((*parent, *covers)),
            },
            _ => return Err(Error::Denied),
        };

        let scope = self.scope_in(pushed.envelope.header.space);

        push(&self.shared, &scope, pushed).await
    }

    async fn answer(&mut self) -> Result<(), Error> {
        let queued = std::mem::take(&mut self.queued);
        let mut index = 0;

        while index < queued.len() {
            let (space, wanted) = Self::subscriptions_from(&queued[index..]);

            let Some(space) = space else {
                let reply = self.answer_push(&queued[index]).await?;

                self.replies.push_back(reply);
                index += 1;
                continue;
            };

            if !self.answer_subscriptions(space, &wanted).await? {
                self.closed = true;

                return Ok(());
            }

            index += wanted.len();
        }

        Ok(())
    }
}

impl<D: CloudDb> Channel for CloudChannel<D> {
    async fn send(&mut self, message: &Client) -> Result<(), Error> {
        if self.closed {
            return Err(Error::Network);
        }

        if self.queued.len() >= MAX_QUEUED {
            return Err(Error::Denied);
        }

        self.queued.push(message.clone());

        Ok(())
    }

    async fn receive(&mut self) -> Result<Server, Error> {
        if self.replies.is_empty()
            && !self.closed
            && let Err(error) = self.answer().await
        {
            self.closed = true;
            self.queued.clear();

            return Err(error);
        }

        self.replies.pop_front().ok_or(Error::Network)
    }
}
