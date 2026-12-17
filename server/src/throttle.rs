use axum::http::HeaderMap;
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

const MAX_TRACKED: usize = 65536;
const SWEEP_INTERVAL: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const LOGIN_ATTEMPTS: u32 = 10;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
const CLIENT_STARTS: u32 = 30;
const CLIENT_REQUESTS: u32 = 3000;
const ACCOUNT_REQUESTS: u32 = 1800;
const ACCOUNT_MESSAGES: u32 = 12000;
const CLIENT_TRANSFERS: u32 = 24000;
const ACCOUNT_TRANSFERS: u32 = 12000;
const FORWARDED_FOR: &str = "x-forwarded-for";

struct Window {
    opened: Instant,
    used: u32,
}

struct Windows {
    open: HashMap<String, Window>,
    swept: Instant,
}

impl Windows {
    fn has_room(&mut self, period: Duration) -> bool {
        if self.open.len() < MAX_TRACKED {
            return true;
        }

        if self.swept.elapsed() < SWEEP_INTERVAL {
            return false;
        }

        self.swept = Instant::now();
        self.open
            .retain(|_, window| window.opened.elapsed() < period);

        self.open.len() < MAX_TRACKED
    }
}

pub struct Throttle {
    budget: u32,
    period: Duration,
    windows: Mutex<Windows>,
}

impl Throttle {
    fn new(budget: u32, period: Duration) -> Self {
        Self {
            budget,
            period,
            windows: Mutex::new(Windows {
                open: HashMap::new(),
                swept: Instant::now(),
            }),
        }
    }

    pub fn logins() -> Self {
        Self::new(LOGIN_ATTEMPTS, LOGIN_WINDOW)
    }

    pub fn clients() -> Self {
        Self::new(CLIENT_STARTS, MINUTE)
    }

    pub fn client_requests() -> Self {
        Self::new(CLIENT_REQUESTS, MINUTE)
    }

    pub fn account_requests() -> Self {
        Self::new(ACCOUNT_REQUESTS, MINUTE)
    }

    pub fn account_messages() -> Self {
        Self::new(ACCOUNT_MESSAGES, MINUTE)
    }

    pub fn client_transfers() -> Self {
        Self::new(CLIENT_TRANSFERS, MINUTE)
    }

    pub fn account_transfers() -> Self {
        Self::new(ACCOUNT_TRANSFERS, MINUTE)
    }

    pub fn allow(&self, key: &str) -> bool {
        let Ok(mut windows) = self.windows.lock() else {
            return false;
        };

        if !windows.open.contains_key(key) && !windows.has_room(self.period) {
            return false;
        }

        let window = windows.open.entry(key.to_owned()).or_insert(Window {
            opened: Instant::now(),
            used: 0,
        });

        if window.opened.elapsed() >= self.period {
            window.opened = Instant::now();
            window.used = 0;
        }

        if window.used >= self.budget {
            return false;
        }

        window.used += 1;

        true
    }

    pub fn forget(&self, key: &str) {
        if let Ok(mut windows) = self.windows.lock() {
            windows.open.remove(key);
        }
    }
}

pub fn forwarded_client(headers: &HeaderMap) -> Option<String> {
    let forwarded = headers
        .get_all(FORWARDED_FOR)
        .iter()
        .next_back()?
        .to_str()
        .ok()?;
    let nearest = forwarded.rsplit(',').next()?.trim();
    let address: IpAddr = nearest.parse().ok()?;

    Some(network(address.to_canonical()))
}

fn network(address: IpAddr) -> String {
    match address {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let segments = v6.segments();

            format!(
                "{:x}:{:x}:{:x}:{:x}::/64",
                segments[0], segments[1], segments[2], segments[3]
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const CLIENT_CHOSEN: &str = "203.0.113.7";
    const PROXY_SEEN: &str = "198.51.100.9";

    fn forwarded(lines: &[&[u8]]) -> HeaderMap {
        let mut headers = HeaderMap::new();

        for line in lines {
            headers.append(FORWARDED_FOR, HeaderValue::from_bytes(line).unwrap());
        }

        headers
    }

    #[test]
    fn the_last_forwarded_for_line_decides_the_key_so_a_second_line_cannot_pick_it() {
        let headers = forwarded(&[CLIENT_CHOSEN.as_bytes(), PROXY_SEEN.as_bytes()]);

        assert_eq!(forwarded_client(&headers).as_deref(), Some(PROXY_SEEN));
    }

    #[test]
    fn an_unusable_last_line_gives_no_key_instead_of_falling_back_to_an_earlier_one() {
        let headers = forwarded(&[CLIENT_CHOSEN.as_bytes(), b"unknown"]);

        assert_eq!(forwarded_client(&headers), None);
    }

    #[test]
    fn the_nearest_entry_of_a_forwarded_list_wins_with_whitespace_trimmed() {
        let line = format!("{CLIENT_CHOSEN}, 10.0.0.1 ,\t {PROXY_SEEN}  ");
        let headers = forwarded(&[line.as_bytes()]);

        assert_eq!(forwarded_client(&headers).as_deref(), Some(PROXY_SEEN));
    }

    #[test]
    fn ipv6_clients_share_a_key_per_slash_64_and_mapped_ipv4_counts_as_ipv4() {
        let cases: [(&[u8], &str); 4] = [
            (b"2001:db8:1:2:3:4:5:6", "2001:db8:1:2::/64"),
            (b"2001:db8:1:2:ffff:ffff:ffff:ffff", "2001:db8:1:2::/64"),
            (b"2001:DB8:A::1", "2001:db8:a:0::/64"),
            (b"::ffff:198.51.100.9", PROXY_SEEN),
        ];

        for (line, key) in cases {
            assert_eq!(
                forwarded_client(&forwarded(&[line])).as_deref(),
                Some(key),
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_missing_unparsable_or_non_ascii_forwarded_for_gives_no_key() {
        assert_eq!(forwarded_client(&HeaderMap::new()), None);

        for line in [
            &b""[..],
            b"unknown",
            b"203.0.113.7:8080",
            b"[2001:db8::1]",
            b"203.0.113.7,",
            b"203.0.113.7, ",
            b"203.0.113.\xc3\xa4",
            "203.0.113.7, \u{e4}".as_bytes(),
        ] {
            assert_eq!(forwarded_client(&forwarded(&[line])), None, "{line:?}");
        }
    }

    #[test]
    fn a_window_counts_down_and_forgetting_resets_it() {
        let throttle = Throttle::new(2, MINUTE);

        assert!(throttle.allow("a"));
        assert!(throttle.allow("a"));
        assert!(!throttle.allow("a"));
        assert!(throttle.allow("b"));
        throttle.forget("a");
        assert!(throttle.allow("a"));
    }

    #[test]
    fn a_full_table_refuses_new_keys_instead_of_evicting_running_ones() {
        let throttle = Throttle::new(1, MINUTE);

        for n in 0..MAX_TRACKED {
            assert!(throttle.allow(&n.to_string()));
        }

        assert!(!throttle.allow("newcomer"));
        assert!(!throttle.allow("0"));
        assert_eq!(throttle.windows.lock().unwrap().open.len(), MAX_TRACKED);
    }

    #[test]
    fn expired_windows_make_room_at_the_next_sweep() {
        let throttle = Throttle::new(1, Duration::ZERO);

        for n in 0..MAX_TRACKED {
            throttle.allow(&n.to_string());
        }

        throttle.windows.lock().unwrap().swept = Instant::now() - SWEEP_INTERVAL;
        assert!(throttle.allow("newcomer"));
        assert!(throttle.windows.lock().unwrap().open.len() <= 1);
    }
}
