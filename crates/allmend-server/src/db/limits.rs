// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rate-limit buckets every replica shares (R-3.8.10, docs/proposals/app-sync.md §3.18): one row
//! per kind of request and key, taken from and refilled in one atomic statement, so N replicas
//! allow the limit once, not N times. Postgres only; SQLite keeps its buckets in its one process
//! ([`crate::ratelimit`]).

use std::time::Duration;

use super::{Backend, Db, DbError};
use crate::ratelimit::Limit;

/// The SHA-256 (hex) a bucket's key is stored as: keys can be email or client addresses, which
/// are never kept in the database for this.
fn key_hash(key: &str) -> String {
    use sha2::Digest as _;
    hex::encode(sha2::Sha256::digest(key.as_bytes()))
}

/// The refill rate in tokens per millisecond.
fn per_ms(limit: Limit) -> f64 {
    f64::from(limit.per_minute) / 60_000.0
}

/// How long until a bucket holding `tokens` has one again.
pub(crate) fn wait_for(tokens: f64, limit: Limit) -> Duration {
    let per_second = f64::from(limit.per_minute) / 60.0;
    if per_second > 0.0 {
        Duration::from_secs_f64(((1.0 - tokens) / per_second).max(0.0))
    } else {
        Duration::from_secs(3600)
    }
}

/// How long a bucket left alone takes to fill up again, in milliseconds (`None`: never, at a
/// zero rate). A bucket untouched that long holds nothing a new one would not.
pub(crate) fn full_after_ms(limit: Limit) -> Option<i64> {
    if limit.per_minute == 0 {
        return None;
    }
    // Rounded up, so a pruned bucket was full.
    let ms = (u64::from(limit.burst) * 60_000).div_ceil(u64::from(limit.per_minute));
    Some(i64::try_from(ms).unwrap_or(i64::MAX))
}

impl Db {
    /// Takes one request from the shared bucket of `kind` and `key` at `now_ms` (unix
    /// milliseconds; a replica whose clock is behind refills nothing and never moves the
    /// bucket back). `Ok(Err(wait))` when the bucket is empty: how long until the next request
    /// is allowed.
    ///
    /// # Errors
    /// Database failures, and a call on SQLite (whose buckets are in process).
    pub async fn take_rate_token(
        &self,
        kind: &str,
        key: &str,
        limit: Limit,
        now_ms: i64,
    ) -> Result<Result<(), Duration>, DbError> {
        if self.backend != Backend::Postgres {
            return Err(DbError::Corrupt("shared rate limit on SQLite"));
        }
        // The bucket as refilled up to now, then one taken when it has one: all in the one
        // statement, under the row's lock, so racing replicas never both take the last one.
        let (tokens, taken): (f64, i64) = sqlx::query_as(
            "INSERT INTO rate_limits AS b (kind, key_hash, tokens, updated_ms, taken) \
             VALUES ($1, $2, CASE WHEN $3 >= 1 THEN $3 - 1 ELSE $3 END, $4, \
                     CASE WHEN $3 >= 1 THEN 1 ELSE 0 END) \
             ON CONFLICT (kind, key_hash) DO UPDATE SET \
               tokens = CASE \
                 WHEN LEAST($3, b.tokens + GREATEST(0, $4 - b.updated_ms) * $5) >= 1 \
                 THEN LEAST($3, b.tokens + GREATEST(0, $4 - b.updated_ms) * $5) - 1 \
                 ELSE LEAST($3, b.tokens + GREATEST(0, $4 - b.updated_ms) * $5) END, \
               taken = CASE \
                 WHEN LEAST($3, b.tokens + GREATEST(0, $4 - b.updated_ms) * $5) >= 1 \
                 THEN 1 ELSE 0 END, \
               updated_ms = GREATEST(b.updated_ms, $4) \
             RETURNING tokens, taken",
        )
        .bind(kind)
        .bind(key_hash(key))
        .bind(f64::from(limit.burst))
        .bind(now_ms)
        .bind(per_ms(limit))
        .fetch_one(&self.pool)
        .await?;
        Ok(if taken == 1 {
            Ok(())
        } else {
            Err(wait_for(tokens, limit))
        })
    }

    /// Deletes the shared buckets of `kind` untouched since before `before_ms`: full again, so
    /// a new bucket is the same. Returns how many. A no-op on SQLite.
    ///
    /// # Errors
    /// Database failures.
    pub async fn prune_rate_limits(&self, kind: &str, before_ms: i64) -> Result<u64, DbError> {
        if self.backend != Backend::Postgres {
            return Ok(0);
        }
        Ok(
            sqlx::query("DELETE FROM rate_limits WHERE kind = $1 AND updated_ms < $2")
                .bind(kind)
                .bind(before_ms)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn keys_are_stored_only_as_hashes() {
        let h = key_hash("email:someone@example.com");
        assert_eq!(h.len(), 64);
        assert!(!h.contains("example"));
        assert_ne!(h, key_hash("email:someone@example.org"));
    }

    #[test]
    fn a_bucket_fills_up_after_burst_over_rate_minutes() {
        let limit = |burst, per_minute| Limit { burst, per_minute };
        assert_eq!(full_after_ms(limit(10, 5)), Some(120_000));
        assert_eq!(full_after_ms(limit(20, 10)), Some(120_000));
        assert_eq!(full_after_ms(limit(1, 7)), Some(8572));
        assert_eq!(full_after_ms(limit(0, 5)), Some(0));
        assert_eq!(full_after_ms(limit(5, 0)), None);
    }

    #[test]
    fn the_wait_is_until_one_token_is_back() {
        let limit = Limit {
            burst: 10,
            per_minute: 60,
        };
        assert_eq!(wait_for(0.0, limit), Duration::from_secs(1));
        assert_eq!(wait_for(0.5, limit), Duration::from_millis(500));
        assert_eq!(wait_for(1.0, limit), Duration::ZERO);
        assert_eq!(
            wait_for(
                0.0,
                Limit {
                    burst: 0,
                    per_minute: 0
                }
            ),
            Duration::from_secs(3600)
        );
    }
}
