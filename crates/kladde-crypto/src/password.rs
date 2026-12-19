use crate::{Invalid, Key};
use argon2::{Algorithm, Argon2, Params, Version};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

pub const SALT_BYTES: usize = 16;

const MIN_MEMORY_KIB: u32 = 65_536;

const MAX_MEMORY_KIB: u32 = 262_144;

const MIN_PASSES: u32 = 3;

const MAX_PASSES: u32 = 12;

const LANES: u32 = 1;

const KEY_BYTES: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cost {
    pub memory_kib: u32,
    pub passes: u32,
}

impl Cost {
    pub const STANDARD: Cost = Cost {
        memory_kib: 131_072,
        passes: 4,
    };

    pub fn checked(self) -> Result<Self, Invalid> {
        let memory = (MIN_MEMORY_KIB..=MAX_MEMORY_KIB).contains(&self.memory_kib);
        let passes = (MIN_PASSES..=MAX_PASSES).contains(&self.passes);

        match memory && passes {
            true => Ok(self),
            false => Err(Invalid),
        }
    }
}

pub fn salt() -> [u8; SALT_BYTES] {
    crate::random()
}

pub fn stretch(password: &[u8], salt: &[u8; SALT_BYTES], cost: Cost) -> Result<Key, Invalid> {
    let cost = cost.checked()?;
    let params =
        Params::new(cost.memory_kib, cost.passes, LANES, Some(KEY_BYTES)).map_err(|_| Invalid)?;
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);

    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, key.as_mut())
        .map_err(|_| Invalid)?;

    Ok(key)
}
