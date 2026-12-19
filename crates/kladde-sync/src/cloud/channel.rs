use super::Scope;
use super::db::CloudDb;
use super::history::{Planned, page, plan};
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
    queued: VecDeque<Client>,
    reading: VecDeque<(Scope, Planned)>,
    replies: VecDeque<Server>,
    closed: bool,
}

impl<D: CloudDb> CloudChannel<D> {
    pub fn new(shared: Arc<Shared<D>>, scope: Scope) -> Self {
        Self {
            shared,
            scope,
            queued: VecDeque::new(),
            reading: VecDeque::new(),
            replies: VecDeque::new(),
            closed: false,
        }
    }

    fn subscriptions_from(queued: &VecDeque<Client>) -> (Option<Uuid>, Vec<(Uuid, i64)>) {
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

    fn refuse(&mut self) {
        self.replies.push_back(Server::Conflict);
        self.closed = true;
        self.reading.clear();
        self.queued.clear();
    }

    async fn read_next(&mut self) -> Result<(), Error> {
        let Self {
            shared,
            reading,
            replies,
            ..
        } = self;
        let Some((scope, planned)) = reading.front_mut() else {
            return Ok(());
        };

        let Planned::Read(next) = planned else {
            self.refuse();

            return Ok(());
        };

        let page = page(shared, scope, next).await?;

        replies.extend(page.replies);

        if page.done {
            reading.pop_front();
        }

        Ok(())
    }

    async fn take_next(&mut self) -> Result<(), Error> {
        let (space, wanted) = Self::subscriptions_from(&self.queued);

        let Some(space) = space else {
            let Some(message) = self.queued.pop_front() else {
                return Ok(());
            };

            let reply = self.answer_push(&message).await?;

            self.replies.push_back(reply);

            return Ok(());
        };

        self.queued.drain(..wanted.len());
        let scope = self.scope_in(space);

        for planned in plan(&self.shared, &scope, &wanted).await? {
            self.reading.push_back((scope, planned));
        }

        Ok(())
    }

    async fn answer(&mut self) -> Result<(), Error> {
        match self.reading.is_empty() {
            false => self.read_next().await,
            true => self.take_next().await,
        }
    }

    fn has_work(&self) -> bool {
        !self.reading.is_empty() || !self.queued.is_empty()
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

        self.queued.push_back(message.clone());

        Ok(())
    }

    async fn receive(&mut self) -> Result<Server, Error> {
        while self.replies.is_empty() && !self.closed && self.has_work() {
            if let Err(error) = self.answer().await {
                self.closed = true;
                self.queued.clear();
                self.reading.clear();

                return Err(error);
            }
        }

        self.replies.pop_front().ok_or(Error::Network)
    }
}
