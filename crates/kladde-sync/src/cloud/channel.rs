use super::Scope;
use super::db::CloudDb;
use super::history::{Planned, Reading, complete_assets, page, plan, prefetch};
use super::pushes::{GROUPED_PUSHES, Push, push, push_group};
use super::shared::Shared;
use crate::{Error, remote::Channel};
use kladde_protocol::{Client, Server};
use std::{collections::VecDeque, sync::Arc};
use uuid::Uuid;

const MAX_QUEUED: usize = 64;

pub const PULLS_AT_ONCE: usize = MAX_QUEUED;

pub struct CloudChannel<D: CloudDb> {
    shared: Arc<Shared<D>>,
    scope: Scope,
    queued: VecDeque<Client>,
    reading: VecDeque<(Scope, Planned)>,
    replies: VecDeque<Server>,
    closed: bool,
    failure: Option<Error>,
}

fn push_of(message: &Client) -> Option<Push> {
    match message {
        Client::PushUpdate(envelope) => Some(Push {
            envelope: envelope.clone(),
            snapshot: None,
        }),
        Client::PushSnapshot {
            envelope,
            parent,
            covers,
        } => Some(Push {
            envelope: envelope.clone(),
            snapshot: Some((*parent, *covers)),
        }),
        _ => None,
    }
}

fn joins(group: &[Push], push: &Push) -> bool {
    let header = &push.envelope.header;

    group.iter().all(|known| {
        let seen = &known.envelope.header;

        seen.space == header.space && seen.doc != header.doc
    })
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
            failure: None,
        }
    }

    fn pushes_from(queued: &VecDeque<Client>) -> Vec<Push> {
        let mut group = Vec::new();

        for message in queued.iter().take(GROUPED_PUSHES) {
            let Some(push) = push_of(message) else {
                break;
            };

            if !joins(&group, &push) {
                break;
            }

            group.push(push);
        }

        group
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
        let pushed = push_of(message).ok_or(Error::Denied)?;
        let scope = self.scope_in(pushed.envelope.header.space);

        push(&self.shared, &scope, pushed).await
    }

    async fn take_pushes(&mut self) -> Result<(), Error> {
        let group = Self::pushes_from(&self.queued);

        if group.len() < 2 {
            let Some(message) = self.queued.pop_front() else {
                return Ok(());
            };

            let reply = self.answer_push(&message).await?;

            self.replies.push_back(reply);

            return Ok(());
        }

        self.queued.drain(..group.len());
        let scope = self.scope_in(group[0].envelope.header.space);

        for result in push_group(&self.shared, &scope, &group).await {
            self.replies.push_back(result?);
        }

        Ok(())
    }

    fn refuse(&mut self) {
        self.replies.push_back(Server::Conflict);
        self.closed = true;
        self.reading.clear();
        self.queued.clear();
    }

    fn front_reading(&self) -> Option<(Scope, &Reading)> {
        match self.reading.front()? {
            (scope, Planned::Read(first)) => Some((*scope, first)),
            (_, Planned::Refused) => None,
        }
    }

    fn upcoming(&mut self, space: Uuid) -> impl Iterator<Item = &mut Reading> {
        self.reading
            .iter_mut()
            .take_while(move |(next, _)| next.space == space)
            .filter_map(|(_, planned)| match planned {
                Planned::Read(next) => Some(next),
                Planned::Refused => None,
            })
    }

    async fn prefetch_upcoming(&mut self) -> Result<(), Error> {
        let Some((scope, first)) = self.front_reading() else {
            return Ok(());
        };

        if first.awaits_window() {
            let shared = self.shared.clone();

            prefetch(&shared, &scope, self.upcoming(scope.space)).await?;
        }

        let Some((scope, first)) = self.front_reading() else {
            return Ok(());
        };

        if !first.awaits_assets() {
            return Ok(());
        }

        let shared = self.shared.clone();

        complete_assets(&shared, &scope, self.upcoming(scope.space)).await
    }

    async fn read_next(&mut self) -> Result<(), Error> {
        self.prefetch_upcoming().await?;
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
            return self.take_pushes().await;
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
                self.failure = Some(error);
            }
        }

        match self.replies.pop_front() {
            Some(reply) => Ok(reply),
            None => Err(self.failure.take().unwrap_or(Error::Network)),
        }
    }
}
