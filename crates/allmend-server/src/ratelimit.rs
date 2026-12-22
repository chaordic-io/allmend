// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rate limiting (R-3.8.10): one token bucket per kind of request and key.
//!
//! With Postgres the buckets are rows every replica shares ([`Limiter::Shared`], `db::limits`),
//! so N replicas allow the limit once (docs/proposals/app-sync.md §3.18). With SQLite, which one
//! process serves, each bucket lives in that process ([`RateLimiter`]).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::db::{Backend, Db, DbError};

/// A limit: a burst of `burst` requests, refilled at `per_minute` requests per minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    /// Requests allowed at once.
    pub burst: u32,
    /// Requests added back per minute.
    pub per_minute: u32,
}

/// The buckets for one kind of request: in this process (SQLite) or shared by every replica
/// through the account database (Postgres).
#[derive(Debug)]
pub enum Limiter {
    /// In this process.
    Local(RateLimiter),
    /// Rows in the account database, named by `kind`.
    Shared {
        /// The kind of request, the buckets' name in the database.
        kind: &'static str,
        /// The limit.
        limit: Limit,
        /// The account database.
        db: Db,
    },
}

/// Why a request is not let through.
#[derive(Debug, thiserror::Error)]
pub enum LimitError {
    /// The bucket is empty: how long until the next request is allowed.
    #[error("rate limited")]
    Limited(Duration),
    /// The shared buckets could not be reached (a failed dependency).
    #[error(transparent)]
    Db(#[from] DbError),
}

impl Limiter {
    /// The buckets of `kind` with `limit`: shared on Postgres, in process on SQLite.
    #[must_use]
    pub fn new(kind: &'static str, limit: Limit, db: &Db) -> Self {
        match db.backend() {
            Backend::Postgres => Self::Shared {
                kind,
                limit,
                db: db.clone(),
            },
            Backend::Sqlite => Self::Local(RateLimiter::new(limit)),
        }
    }

    /// Takes one request from `key`'s bucket now.
    ///
    /// # Errors
    /// [`LimitError`].
    pub async fn check(&self, key: &str) -> Result<(), LimitError> {
        match self {
            Self::Local(limiter) => limiter
                .check(key, Instant::now())
                .map_err(LimitError::Limited),
            Self::Shared { kind, limit, db } => db
                .take_rate_token(kind, key, *limit, now_ms())
                .await?
                .map_err(LimitError::Limited),
        }
    }

    /// Deletes the shared buckets that have filled up again (a no-op in process, where full
    /// buckets are dropped as the map grows). Returns how many.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune(&self) -> Result<u64, DbError> {
        match self {
            Self::Local(_) => Ok(0),
            Self::Shared { kind, limit, db } => match crate::db::full_after_ms(*limit) {
                Some(full) => {
                    db.prune_rate_limits(kind, now_ms().saturating_sub(full))
                        .await
                }
                None => Ok(0),
            },
        }
    }
}

/// Every kind of request with a limit (R-3.8.10), one [`Limiter`] each, kept in one place so
/// the request paths and the GC pass that prunes them can never disagree on the set.
#[derive(Debug)]
pub struct Limiters {
    /// Login attempts, per client address and per email.
    pub login: Limiter,
    /// Sign-ups, per client address.
    pub signup: Limiter,
    /// Token creation (agent tokens, invites), per user.
    pub token_create: Limiter,
    /// OAuth token requests, per client address.
    pub oauth_token: Limiter,
    /// OAuth client registrations, per client address.
    pub oauth_register: Limiter,
    /// Client error reports, per device (R-3.8.18).
    pub client_errors: Limiter,
}

impl Limiters {
    /// The limiters `config` sets, shared through `db` on Postgres. Each kind is named as its
    /// `[limits]` key.
    #[must_use]
    pub fn new(config: &crate::config::LimitsConfig, db: &Db) -> Self {
        let crate::config::LimitsConfig {
            login,
            signup,
            token_create,
            oauth_token,
            oauth_register,
            client_errors,
        } = *config;
        Self {
            login: Limiter::new("login", login, db),
            signup: Limiter::new("signup", signup, db),
            token_create: Limiter::new("token_create", token_create, db),
            oauth_token: Limiter::new("oauth_token", oauth_token, db),
            oauth_register: Limiter::new("oauth_register", oauth_register, db),
            client_errors: Limiter::new("client_errors", client_errors, db),
        }
    }

    /// Every limiter. Destructured, so a limiter added to the struct and left out here does not
    /// compile.
    #[must_use]
    pub fn all(&self) -> [&Limiter; 6] {
        let Self {
            login,
            signup,
            token_create,
            oauth_token,
            oauth_register,
            client_errors,
        } = self;
        [
            login,
            signup,
            token_create,
            oauth_token,
            oauth_register,
            client_errors,
        ]
    }

    /// Deletes every limiter's shared buckets that have filled up again (R-3.8.10; Postgres
    /// only). Returns how many.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune(&self) -> Result<u64, DbError> {
        let mut deleted = 0;
        for limiter in self.all() {
            deleted += limiter.prune().await?;
        }
        Ok(deleted)
    }
}

/// The system's clock in unix milliseconds, the time shared buckets count in (each replica's
/// own; one that is behind refills nothing).
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The buckets for one kind of request in this process.
#[derive(Debug)]
pub struct RateLimiter {
    limit: Limit,
    buckets: Mutex<HashMap<String, Bucket>>,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// The most buckets kept before full ones are dropped.
const MAX_BUCKETS: usize = 100_000;

impl RateLimiter {
    /// A limiter with this limit.
    #[must_use]
    pub fn new(limit: Limit) -> Self {
        Self {
            limit,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one request from `key`'s bucket.
    ///
    /// # Errors
    /// When the bucket is empty: how long until the next request is allowed.
    pub fn check(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let burst = f64::from(self.limit.burst);
        let per_second = f64::from(self.limit.per_minute) / 60.0;
        // A poisoned lock only means another request panicked mid-update; the counts are still
        // usable.
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if buckets.len() >= MAX_BUCKETS {
            evict(&mut buckets, now, burst, per_second);
        }
        let bucket = buckets.entry(key.to_owned()).or_insert(Bucket {
            tokens: burst,
            updated: now,
        });
        bucket.tokens = refilled(*bucket, now, burst, per_second);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else if per_second > 0.0 {
            Err(Duration::from_secs_f64((1.0 - bucket.tokens) / per_second))
        } else {
            Err(Duration::from_secs(3600))
        }
    }
}

/// Drops the full buckets (they hold nothing a new one would not); if that is not enough, the
/// least recently used ones too, down to three quarters of the cap, so the map stays bounded and
/// the next scan is far off. An evicted bucket starts full again: a client that sprays keys
/// gets at most a fresh burst per key, never unbounded memory or a scan per request.
fn evict(buckets: &mut HashMap<String, Bucket>, now: Instant, burst: f64, per_second: f64) {
    buckets.retain(|_, b| refilled(*b, now, burst, per_second) < burst);
    let keep = MAX_BUCKETS / 4 * 3;
    if buckets.len() > keep {
        let mut ages: Vec<(Instant, String)> = buckets
            .iter()
            .map(|(k, b)| (b.updated, k.clone()))
            .collect();
        let cut = buckets.len() - keep;
        ages.select_nth_unstable(cut);
        for (_, key) in &ages[..cut] {
            buckets.remove(key);
        }
    }
}

fn refilled(bucket: Bucket, now: Instant, burst: f64, per_second: f64) -> f64 {
    let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
    (bucket.tokens + elapsed * per_second).min(burst)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    // R-3.8.10
    #[test]
    fn allows_a_burst_then_refills() {
        let limiter = RateLimiter::new(Limit {
            burst: 2,
            per_minute: 60,
        });
        let t0 = Instant::now();
        assert!(limiter.check("a", t0).is_ok());
        assert!(limiter.check("a", t0).is_ok());
        let wait = limiter.check("a", t0).unwrap_err();
        assert!(wait <= Duration::from_secs(1) && wait > Duration::ZERO);
        // Other keys have their own bucket.
        assert!(limiter.check("b", t0).is_ok());
        assert!(limiter.check("a", t0 + Duration::from_secs(1)).is_ok());
        assert!(limiter.check("a", t0 + Duration::from_secs(1)).is_err());
        // Never more than the burst, however long the wait.
        let later = t0 + Duration::from_secs(3600);
        assert!(limiter.check("a", later).is_ok());
        assert!(limiter.check("a", later).is_ok());
        assert!(limiter.check("a", later).is_err());
    }

    #[test]
    fn a_zero_rate_waits_an_hour() {
        let limiter = RateLimiter::new(Limit {
            burst: 0,
            per_minute: 0,
        });
        assert_eq!(
            limiter.check("a", Instant::now()),
            Err(Duration::from_secs(3600))
        );
    }

    #[test]
    fn drops_full_buckets_when_too_many() {
        let limiter = RateLimiter::new(Limit {
            burst: 1,
            per_minute: 60,
        });
        let t0 = Instant::now();
        for i in 0..MAX_BUCKETS {
            limiter.buckets.lock().unwrap().insert(
                i.to_string(),
                Bucket {
                    tokens: 1.0,
                    updated: t0,
                },
            );
        }
        assert!(limiter.check("new", t0).is_ok());
        assert_eq!(limiter.buckets.lock().unwrap().len(), 1);
    }

    #[test]
    fn evicts_the_oldest_busy_buckets_when_too_many_are_not_full() {
        let limiter = RateLimiter::new(Limit {
            burst: 10,
            per_minute: 5,
        });
        let t0 = Instant::now();
        {
            let mut buckets = limiter.buckets.lock().unwrap();
            for i in 0..MAX_BUCKETS {
                // Used once each, so none is full: a client spraying keys.
                buckets.insert(
                    i.to_string(),
                    Bucket {
                        tokens: 9.0,
                        updated: t0 + Duration::from_nanos(u64::try_from(i).unwrap()),
                    },
                );
            }
        }
        let later = t0 + Duration::from_secs(1);
        assert!(limiter.check("new", later).is_ok());
        let buckets = limiter.buckets.lock().unwrap();
        assert_eq!(buckets.len(), MAX_BUCKETS / 4 * 3 + 1);
        assert!(!buckets.contains_key("0"));
        assert!(buckets.contains_key(&(MAX_BUCKETS - 1).to_string()));
        assert!(buckets.contains_key("new"));
    }
}
