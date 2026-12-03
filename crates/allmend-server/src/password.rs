// SPDX-License-Identifier: AGPL-3.0-or-later
//! Passwords for local accounts (R-3.8.3): Argon2id with the library's default parameters,
//! hashed off the async runtime.

use std::fmt;
use std::sync::OnceLock;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher as _, PasswordVerifier as _};

/// The shortest password accepted, in characters.
pub const MIN_CHARS: usize = 12;
/// The longest password accepted, in bytes (bounds the hashing work per request).
pub const MAX_BYTES: usize = 1024;

/// A password as typed. `Debug` is redacted.
#[derive(Clone)]
pub struct Password(String);

/// Why a password was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PasswordError {
    /// Fewer than [`MIN_CHARS`] characters.
    #[error("password too short")]
    TooShort,
    /// More than [`MAX_BYTES`] bytes.
    #[error("password too long")]
    TooLong,
}

/// Hashing failed (a bug or resource exhaustion, never a wrong password).
#[derive(Debug, thiserror::Error)]
#[error("password hashing failed: {0}")]
pub struct HashError(String);

impl Password {
    /// Checks a new password's length.
    ///
    /// # Errors
    /// When the password is too short or too long.
    pub fn new(raw: String) -> Result<Self, PasswordError> {
        if raw.len() > MAX_BYTES {
            Err(PasswordError::TooLong)
        } else if raw.chars().count() < MIN_CHARS {
            Err(PasswordError::TooShort)
        } else {
            Ok(Self(raw))
        }
    }

    /// A password presented at login: only the length bound applies, so an account created
    /// under other rules can still sign in.
    #[must_use]
    pub fn presented(raw: String) -> Option<Self> {
        (raw.len() <= MAX_BYTES).then_some(Self(raw))
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(<redacted>)")
    }
}

/// Hashes a password into a PHC string (`$argon2id$...`).
///
/// # Errors
/// When hashing fails.
pub async fn hash(password: Password) -> Result<String, HashError> {
    tokio::task::spawn_blocking(move || hash_blocking(&password))
        .await
        .map_err(|e| HashError(e.to_string()))?
}

fn hash_blocking(password: &Password) -> Result<String, HashError> {
    Argon2::default()
        .hash_password(password.0.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| HashError(e.to_string()))
}

/// Checks a password against a stored PHC string. With `None` (no such account) it checks
/// against a fixed hash, so an unknown email takes as long as a wrong password (R-3.8.4).
///
/// # Errors
/// When the stored hash cannot be read or hashing fails.
pub async fn verify(password: Password, stored: Option<String>) -> Result<bool, HashError> {
    tokio::task::spawn_blocking(move || {
        let known = stored.is_some();
        let stored = match stored {
            Some(s) => s,
            None => dummy_hash()?.to_owned(),
        };
        let parsed = PasswordHash::new(&stored).map_err(|e| HashError(e.to_string()))?;
        let ok = Argon2::default()
            .verify_password(password.0.as_bytes(), &parsed)
            .is_ok();
        Ok(known && ok)
    })
    .await
    .map_err(|e| HashError(e.to_string()))?
}

fn dummy_hash() -> Result<&'static str, HashError> {
    static DUMMY: OnceLock<String> = OnceLock::new();
    if let Some(h) = DUMMY.get() {
        return Ok(h);
    }
    let h = hash_blocking(&Password("not-a-real-password".to_owned()))?;
    Ok(DUMMY.get_or_init(|| h))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    // R-3.8.3
    #[test]
    fn length_rules() {
        assert_eq!(
            Password::new("short".into()).err(),
            Some(PasswordError::TooShort)
        );
        assert_eq!(
            Password::new("ééééééééééé".into()).err(),
            Some(PasswordError::TooShort)
        );
        assert!(Password::new("twelve chars".into()).is_ok());
        assert_eq!(
            Password::new("x".repeat(MAX_BYTES + 1)).err(),
            Some(PasswordError::TooLong)
        );
        assert!(Password::presented("short".into()).is_some());
        assert!(Password::presented("x".repeat(MAX_BYTES + 1)).is_none());
        assert!(!format!("{:?}", Password::new("twelve chars".into()).unwrap()).contains("twelve"));
    }

    // R-3.8.3 R-3.8.4
    #[tokio::test]
    async fn hashes_with_argon2id_and_verifies() {
        let pw = Password::new("correct horse battery".into()).unwrap();
        let stored = hash(pw.clone()).await.unwrap();
        assert!(stored.starts_with("$argon2id$"));
        assert!(!stored.contains("correct horse"));
        assert!(verify(pw.clone(), Some(stored.clone())).await.unwrap());
        let wrong = Password::presented("wrong password!".into()).unwrap();
        assert!(!verify(wrong, Some(stored)).await.unwrap());
        // An unknown account never verifies, even with the dummy password.
        let dummy = Password::presented("not-a-real-password".into()).unwrap();
        assert!(!verify(dummy, None).await.unwrap());
        assert!(verify(pw, Some("not a phc string".into())).await.is_err());
    }
}
