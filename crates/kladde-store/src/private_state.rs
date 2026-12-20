use crate::{Error, Store};
use rusqlite::{OptionalExtension, params};

pub(crate) const SET_STATE: &str =
    "INSERT INTO private_state VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET value=excluded.value";

pub(crate) const CLEAR_STATE: &str = "DELETE FROM private_state WHERE id=?1";

const KEYS_WITH_PREFIX: &str = "SELECT id FROM private_state WHERE substr(id,1,length(?1))=?1";
const KEYS_IN_RANGE: &str =
    "SELECT id FROM private_state WHERE id>=?1 AND id<?2 AND substr(id,1,length(?1))=?1";
const CLEAR_WITH_PREFIX: &str = "DELETE FROM private_state WHERE substr(id,1,length(?1))=?1";
const CLEAR_IN_RANGE: &str =
    "DELETE FROM private_state WHERE id>=?1 AND id<?2 AND substr(id,1,length(?1))=?1";

fn prefix_end(prefix: &str) -> Option<String> {
    let last = prefix.chars().last()?;
    let next = (u32::from(last) + 1..=u32::from(char::MAX)).find_map(char::from_u32)?;
    let mut end = prefix[..prefix.len() - last.len_utf8()].to_owned();

    end.push(next);

    Some(end)
}

impl Store {
    pub fn state(&self, id: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(self
            .0
            .query_row("SELECT value FROM private_state WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    pub fn has_state(&self, id: &str) -> Result<bool, Error> {
        Ok(self.0.query_row(
            "SELECT exists(SELECT 1 FROM private_state WHERE id=?1)",
            [id],
            |r| r.get(0),
        )?)
    }

    pub fn set_state(&self, id: &str, value: &[u8]) -> Result<(), Error> {
        self.0.execute(SET_STATE, params![id, value])?;

        Ok(())
    }

    pub fn state_keys(&self, prefix: &str) -> Result<Vec<String>, Error> {
        let Some(end) = prefix_end(prefix) else {
            return Ok(self
                .0
                .prepare(KEYS_WITH_PREFIX)?
                .query_map([prefix], |r| r.get(0))?
                .collect::<Result<_, _>>()?);
        };

        Ok(self
            .0
            .prepare(KEYS_IN_RANGE)?
            .query_map(params![prefix, end], |r| r.get(0))?
            .collect::<Result<_, _>>()?)
    }

    pub fn clear_state(&self, key: &str) -> Result<(), Error> {
        self.0.execute(CLEAR_STATE, [key])?;

        Ok(())
    }

    pub fn clear_states_under(&mut self, prefixes: &[&str]) -> Result<(), Error> {
        if prefixes.iter().any(|prefix| prefix.is_empty()) {
            return Err(Error::Invalid);
        }

        let tx = self.0.transaction()?;

        for prefix in prefixes {
            match prefix_end(prefix) {
                Some(end) => tx.execute(CLEAR_IN_RANGE, params![prefix, end])?,
                None => tx.execute(CLEAR_WITH_PREFIX, [prefix])?,
            };
        }

        tx.commit()?;

        Ok(())
    }

    pub fn replace_states(
        &mut self,
        set: &[(String, &[u8])],
        cleared: &[&str],
    ) -> Result<(), Error> {
        let tx = self.0.transaction()?;

        for (id, value) in set {
            tx.execute(SET_STATE, params![id, value])?;
        }

        for id in cleared {
            tx.execute(CLEAR_STATE, [id])?;
        }

        tx.commit()?;

        Ok(())
    }
}
