// SPDX-License-Identifier: AGPL-3.0-or-later
//! Wall-clock time as unix seconds, the unit the account database stores.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// The server's clock. Cloning shares it. The default follows the system's clock; tests use
/// [`Clock::frozen`], whose time moves only when they move it forward with [`Clock::advance`], so
/// an expiry checked a second short of its limit is not reached by the system's clock ticking
/// meanwhile.
#[derive(Debug, Clone, Default)]
pub struct Clock {
    /// The frozen instant the offset counts from; `None` follows the system's clock.
    frozen_at: Option<i64>,
    offset: Arc<AtomicI64>,
}

impl Clock {
    /// A clock stopped at the system's time now: [`Clock::now`] stays where it is until
    /// [`Clock::advance`] moves it. For tests; the server runs on [`Clock::default`].
    #[must_use]
    pub fn frozen() -> Self {
        Self {
            frozen_at: Some(system_now()),
            offset: Arc::default(),
        }
    }

    /// Now, in unix seconds.
    #[must_use]
    pub fn now(&self) -> i64 {
        self.frozen_at
            .unwrap_or_else(system_now)
            .saturating_add(self.offset.load(Ordering::Relaxed))
    }

    /// Moves this clock (and its clones) forward by `seconds`.
    pub fn advance(&self, seconds: i64) {
        self.offset.fetch_add(seconds, Ordering::Relaxed);
    }
}

/// The system's clock, in unix seconds.
fn system_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Formats unix seconds as an RFC 3339 timestamp in UTC, the form the API sends.
#[must_use]
pub fn rfc3339(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds)
        .map_or_else(|_| String::from("invalid"), |t| t.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn advances_shared_clones() {
        let clock = Clock::default();
        let copy = clock.clone();
        let before = copy.now();
        clock.advance(3600);
        assert!(copy.now() >= before + 3600);
    }

    #[test]
    fn follows_the_system_clock_by_default() {
        let before = system_now();
        let now = Clock::default().now();
        assert!(now >= before && now <= system_now(), "{now}");
    }

    #[test]
    fn a_frozen_clock_moves_only_when_advanced() {
        // Regression: tests checking an expiry a second short of its limit saw it reached
        // when the system's second ticked between the write and the check.
        let clock = Clock::frozen();
        let copy = clock.clone();
        let at = clock.now();
        let start = system_now();
        while system_now() == start {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(copy.now(), at);
        clock.advance(30 * 86_400 - 1);
        assert_eq!(copy.now(), at + 30 * 86_400 - 1);
    }

    #[test]
    fn formats_timestamps() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(i64::MAX), "invalid");
    }
}
