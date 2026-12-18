use serde::Serialize;
use std::sync::atomic::{AtomicU32, Ordering};

pub const LARGE_FILE_BYTES: u64 = 16 * 1024 * 1024;
const ONLINE: u32 = 1;
const EXPENSIVE: u32 = 2;
const CONSTRAINED: u32 = 4;
const KNOWN: u32 = 8;

static STATE: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Network {
    pub online: bool,
    pub expensive: bool,
    pub constrained: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub cellular: bool,
    pub low_data: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Hold {
    Network,
    Wifi,
    Device,
    Power,
    Processing,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            cellular: true,
            low_data: true,
        }
    }
}

pub fn record(online: bool, expensive: bool, constrained: bool) {
    let bits = KNOWN
        | if online { ONLINE } else { 0 }
        | if expensive { EXPENSIVE } else { 0 }
        | if constrained { CONSTRAINED } else { 0 };

    STATE.store(bits, Ordering::SeqCst);
}

pub fn current() -> Network {
    let bits = STATE.load(Ordering::SeqCst);

    if bits & KNOWN == 0 {
        return Network {
            online: true,
            expensive: false,
            constrained: false,
        };
    }

    Network {
        online: bits & ONLINE != 0,
        expensive: bits & EXPENSIVE != 0,
        constrained: bits & CONSTRAINED != 0,
    }
}

pub fn hold(network: Network, rules: Rules, size: u64) -> Option<Hold> {
    if !network.online {
        return Some(Hold::Network);
    }

    if network.expensive && !rules.cellular {
        return Some(Hold::Wifi);
    }

    if network.constrained && rules.low_data && size > LARGE_FILE_BYTES {
        return Some(Hold::Wifi);
    }

    None
}

pub fn largest_allowed(network: Network, rules: Rules) -> Option<u64> {
    match hold(network, rules, 0) {
        Some(_) => None,
        None if hold(network, rules, u64::MAX).is_some() => Some(LARGE_FILE_BYTES),
        None => Some(u64::MAX),
    }
}
