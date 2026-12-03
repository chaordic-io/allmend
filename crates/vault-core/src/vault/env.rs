// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a vault takes from its environment: the time and randomness (R-3.3.14). Injected, so
//! tests are deterministic and the web adapter can supply its own.

use std::sync::{Mutex, PoisonError};

use jiff::{SignedDuration, Timestamp};

use crate::ids::{IdGen, SeededIdGen};

/// A source of the current time.
pub trait Clock: Send + Sync {
    /// The current instant.
    fn now(&self) -> Timestamp;
}

/// The operating system's clock. Not on `wasm32`, where the web adapter supplies one.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

#[cfg(not(target_arch = "wasm32"))]
impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }
}

/// A clock that only moves when told to, for tests.
#[derive(Debug)]
pub struct ManualClock(Mutex<Timestamp>);

impl ManualClock {
    /// A clock standing at `at`.
    #[must_use]
    pub fn new(at: Timestamp) -> Self {
        Self(Mutex::new(at))
    }

    /// Moves the clock to `at`.
    pub fn set(&self, at: Timestamp) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = at;
    }

    /// Moves the clock forward by `by` (it stays put if that leaves the supported range).
    pub fn advance(&self, by: SignedDuration) {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(later) = now.checked_add(by) {
            *now = later;
        }
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Timestamp {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// An [`IdGen`] seeded from the operating system's randomness (R-3.3.14): `getrandom`, which
/// uses `Crypto.getRandomValues` on the web.
///
/// Each value is read from the OS; if the OS source ever fails, it falls back to a generator
/// seeded from the OS at construction, so ids stay unpredictable and the call never fails.
#[derive(Debug, Clone)]
pub struct OsIdGen {
    fallback: SeededIdGen,
}

impl OsIdGen {
    /// A generator backed by the OS.
    ///
    /// # Errors
    /// The OS has no randomness to offer.
    pub fn new() -> Result<Self, getrandom::Error> {
        Ok(Self {
            fallback: SeededIdGen::new(getrandom::u64()?),
        })
    }
}

impl IdGen for OsIdGen {
    fn next_u64(&mut self) -> u64 {
        getrandom::u64().unwrap_or_else(|_| self.fallback.next_u64())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use crate::ids::TaskId;

    #[test]
    fn r_3_3_14_os_ids_are_valid_and_differ() {
        // R-3.3.14
        let mut id_gen = OsIdGen::new().unwrap();
        let a = id_gen.next_u64();
        let b = id_gen.next_u64();
        assert_ne!(a, b);
        let id = TaskId::generate(&mut id_gen, &|_| false).unwrap();
        assert!(TaskId::parse(id.as_str()).is_ok());
        assert_ne!(
            OsIdGen::new().unwrap().next_u64(),
            OsIdGen::new().unwrap().next_u64()
        );
    }

    #[test]
    fn clocks() {
        let at: Timestamp = "2026-11-25T10:00:00Z".parse().unwrap();
        let clock = ManualClock::new(at);
        assert_eq!(clock.now(), at);
        clock.advance(SignedDuration::from_secs(60));
        assert_eq!(clock.now().to_string(), "2026-11-25T10:01:00Z");
        clock.set(at);
        assert_eq!(clock.now(), at);
        assert!(
            SystemClock.now()
                > at.checked_sub(SignedDuration::from_hours(24 * 365))
                    .unwrap()
        );
    }
}
