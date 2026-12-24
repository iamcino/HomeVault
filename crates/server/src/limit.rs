//! Slows down password guessing.

use std::{collections::HashMap, net::IpAddr, sync::Mutex};

use uuid::Uuid;

const WINDOW_SECS: i64 = 15 * 60;
/// Per name and address. Low, because a person rarely mistypes this often.
const PER_ADDRESS: u32 = 10;
/// Per name over all addresses. Higher, so that one stranger cannot lock the
/// owner out with a handful of requests.
const PER_NAME: u32 = 100;
/// Expired entries are dropped once there are this many.
const CLEAN_AT: usize = 10_000;

type Key = (String, Option<IpAddr>);

#[derive(Default)]
pub struct LoginLimit(Mutex<HashMap<Key, (u32, i64)>>);

impl LoginLimit {
    /// Counts one attempt and says whether it may go ahead. Counting comes
    /// first, so attempts made at the same moment are all counted.
    pub fn attempt(&self, name: &str, from: IpAddr, now: i64) -> bool {
        let mut seen = self.0.lock().unwrap();
        if seen.len() >= CLEAN_AT {
            seen.retain(|_, (_, since)| now - *since < WINDOW_SECS);
        }
        let mut count = |key: Key, most: u32| {
            let entry = seen.entry(key).or_insert((0, now));
            if now - entry.1 >= WINDOW_SECS {
                *entry = (0, now);
            }
            entry.0 = entry.0.saturating_add(1);
            entry.0 <= most
        };
        // An address that is over its own limit does not use up the name's.
        count((name.into(), Some(from)), PER_ADDRESS) && count((name.into(), None), PER_NAME)
    }

    /// For the second step of a login. Its codes are short, so all addresses
    /// count together. Nobody gets here without the password, so a stranger
    /// cannot use this to lock the owner out.
    pub fn attempt_code(&self, account: Uuid, now: i64) -> bool {
        let mut seen = self.0.lock().unwrap();
        let entry = seen.entry((format!("code {account}"), None)).or_default();
        if now - entry.1 >= WINDOW_SECS {
            *entry = (0, now);
        }
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= PER_ADDRESS
    }

    pub fn code_was_right(&self, account: Uuid) {
        let mut seen = self.0.lock().unwrap();
        seen.remove(&(format!("code {account}"), None));
    }

    pub fn succeeded(&self, name: &str, from: IpAddr) {
        self.0.lock().unwrap().remove(&(name.into(), Some(from)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        [10, 0, 0, n].into()
    }

    #[test]
    fn one_address_is_stopped_without_locking_the_owner_out() {
        let limit = LoginLimit::default();
        let allowed = (0..1000)
            .filter(|_| limit.attempt("cino", ip(1), 0))
            .count();
        assert_eq!(allowed, 10);
        assert!(limit.attempt("cino", ip(2), 0));
        assert!(limit.attempt("cino", ip(1), WINDOW_SECS));
    }

    #[test]
    fn many_addresses_together_are_stopped_too() {
        let limit = LoginLimit::default();
        let allowed = (0..200)
            .filter(|n| limit.attempt("cino", ip(*n), 0))
            .count();
        assert_eq!(allowed, 100);
    }

    #[test]
    fn a_success_starts_the_count_again() {
        let limit = LoginLimit::default();
        for _ in 0..30 {
            assert!(limit.attempt("cino", ip(1), 0));
            limit.succeeded("cino", ip(1));
        }
    }
}
