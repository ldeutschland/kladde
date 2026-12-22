use crate::throttle::Throttle;
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use uuid::Uuid;

const FAMILIAR_NETWORKS: usize = 16;
const FAMILIAR_TIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub struct SignIns {
    attempts: Throttle,
    strangers: Throttle,
    familiar: Mutex<HashMap<Uuid, HashMap<String, Instant>>>,
}

fn place(account: Uuid, network: Option<&str>) -> String {
    match network {
        Some(network) => format!("{account} {network}"),
        None => account.to_string(),
    }
}

impl SignIns {
    pub fn new() -> Self {
        Self {
            attempts: Throttle::sign_ins(),
            strangers: Throttle::strangers(),
            familiar: Mutex::default(),
        }
    }

    pub fn admit(&self, account: Uuid, network: Option<&str>) -> bool {
        let place = place(account, network);
        let is_stranger = network.is_some_and(|network| !self.is_familiar(account, network));

        if !is_stranger {
            return self.attempts.allow(&place);
        }

        let name = account.to_string();

        self.strangers.has_left(&name) && self.attempts.allow(&place) && self.strangers.allow(&name)
    }

    pub fn succeeded(&self, account: Uuid, network: Option<&str>) {
        self.attempts.forget(&place(account, network));

        if let Some(network) = network {
            self.recognize(account, network);
        }
    }

    pub fn recognize(&self, account: Uuid, network: &str) {
        let Ok(mut accounts) = self.familiar.lock() else {
            return;
        };

        let networks = accounts.entry(account).or_default();

        networks.retain(|_, seen| seen.elapsed() < FAMILIAR_TIME);

        if networks.contains_key(network) || networks.len() < FAMILIAR_NETWORKS {
            networks.insert(network.to_owned(), Instant::now());
        }
    }

    fn is_familiar(&self, account: Uuid, network: &str) -> bool {
        let Ok(accounts) = self.familiar.lock() else {
            return false;
        };

        accounts
            .get(&account)
            .and_then(|networks| networks.get(network))
            .is_some_and(|seen| seen.elapsed() < FAMILIAR_TIME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "198.51.100.9";
    const ATTEMPTS: usize = 10;
    const STRANGER_ATTEMPTS: usize = 50;

    fn admitted(sign_ins: &SignIns, account: Uuid, network: Option<&str>, tries: usize) -> usize {
        (0..tries)
            .filter(|_| sign_ins.admit(account, network))
            .count()
    }

    fn attacked(sign_ins: &SignIns, account: Uuid) -> usize {
        (0..100)
            .map(|n| admitted(sign_ins, account, Some(&format!("203.0.113.{n}")), 20))
            .sum()
    }

    #[test]
    fn one_network_cannot_use_up_the_attempts_of_another() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());

        assert_eq!(
            admitted(&sign_ins, account, Some("203.0.113.7"), 500),
            ATTEMPTS
        );
        assert_eq!(admitted(&sign_ins, account, Some(HOME), 20), ATTEMPTS);
    }

    #[test]
    fn attempts_from_unknown_networks_are_limited_together() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());

        assert_eq!(attacked(&sign_ins, account), STRANGER_ATTEMPTS);
        assert!(!sign_ins.admit(account, Some(HOME)));
        assert!(sign_ins.admit(Uuid::new_v4(), Some(HOME)));
    }

    #[test]
    fn a_network_the_account_uses_stays_admitted_during_an_attack() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());

        sign_ins.recognize(account, HOME);
        attacked(&sign_ins, account);

        assert_eq!(admitted(&sign_ins, account, Some(HOME), 20), ATTEMPTS);
    }

    #[test]
    fn a_signed_in_device_cannot_make_any_number_of_networks_familiar() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());

        sign_ins.recognize(account, HOME);

        for n in 0..100 {
            sign_ins.recognize(account, &format!("203.0.113.{n}"));
        }

        let familiar = sign_ins.familiar.lock().unwrap()[&account].len();

        assert_eq!(familiar, FAMILIAR_NETWORKS);
        assert!(sign_ins.is_familiar(account, HOME));
    }

    #[test]
    fn a_successful_sign_in_frees_the_attempts_of_its_network_only() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());
        let elsewhere = Some("203.0.113.7");

        admitted(&sign_ins, account, Some(HOME), 20);
        admitted(&sign_ins, account, elsewhere, 20);
        sign_ins.succeeded(account, Some(HOME));

        assert!(sign_ins.admit(account, Some(HOME)));
        assert!(!sign_ins.admit(account, elsewhere));
    }

    #[test]
    fn without_a_known_network_the_account_has_one_shared_budget() {
        let (sign_ins, account) = (SignIns::new(), Uuid::new_v4());

        assert_eq!(admitted(&sign_ins, account, None, 20), ATTEMPTS);
        sign_ins.succeeded(account, None);
        assert_eq!(admitted(&sign_ins, account, None, 20), ATTEMPTS);
    }
}
