// SPDX-License-Identifier: AGPL-3.0-or-later
//! Configuration of the S3-compatible vault store (`docs/spec/05-server.md` "Storage").

use std::fmt;

use serde::Deserialize;

/// A secret value: never printed by `Debug` or `Display` (R-3.5.12).
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// Wraps a secret.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret itself, for handing to the S3 client only.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Static S3 credentials. Without them the client uses the instance's credential provider
/// (for example an IAM role).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    /// The access key id.
    pub access_key_id: String,
    /// The secret access key.
    pub secret_access_key: Secret,
    /// A session token for temporary credentials.
    #[serde(default)]
    pub session_token: Option<Secret>,
}

/// Where the vault store lives: an S3-compatible bucket.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct S3Config {
    /// The endpoint URL, e.g. `https://s3.eu-west-1.amazonaws.com`.
    pub endpoint: String,
    /// The bucket.
    pub bucket: String,
    /// The region (`us-east-1` when not set).
    #[serde(default = "default_region")]
    pub region: String,
    /// The key prefix all vaults live under, e.g. `vaults/` (empty: the bucket root). Segments
    /// of `A-Z a-z 0-9 . _ -`, separated by `/`.
    #[serde(default)]
    pub prefix: String,
    /// Static credentials; `None` uses the instance's credential provider.
    #[serde(default)]
    pub credentials: Option<Credentials>,
    /// Path-style requests (`endpoint/bucket/key`) instead of virtual-hosted style
    /// (`bucket.endpoint/key`). Default `true`, which most S3-compatible stores need.
    #[serde(default = "default_true")]
    pub path_style: bool,
    /// Allow a plain `http://` endpoint. Off by default; for a store on a private network or in
    /// tests (R-3.5.12).
    #[serde(default)]
    pub allow_http: bool,
}

fn default_region() -> String {
    "us-east-1".to_owned()
}

const fn default_true() -> bool {
    true
}

/// Why a configuration is not usable.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The bucket name is empty.
    #[error("the bucket must not be empty")]
    Bucket,
    /// The endpoint is not an `https://` URL (or `http://` with `allow_http`).
    #[error("the endpoint must start with https:// (or http:// when allow_http is set)")]
    Endpoint,
    /// The prefix has an empty or invalid segment.
    #[error("the prefix must be '/'-separated segments of A-Z, a-z, 0-9, '.', '_' or '-'")]
    Prefix,
}

impl S3Config {
    /// A configuration with the defaults for everything but the endpoint and bucket.
    #[must_use]
    pub fn new(endpoint: impl Into<String>, bucket: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            bucket: bucket.into(),
            region: default_region(),
            prefix: String::new(),
            credentials: None,
            path_style: true,
            allow_http: false,
        }
    }

    /// Checks the configuration and returns the normalised prefix (no leading or trailing
    /// `/`).
    ///
    /// # Errors
    /// The first [`ConfigError`] found.
    pub fn validate(&self) -> Result<String, ConfigError> {
        if self.bucket.is_empty() {
            return Err(ConfigError::Bucket);
        }
        let https = self.endpoint.starts_with("https://");
        let http = self.endpoint.starts_with("http://");
        if !(https || (http && self.allow_http)) {
            return Err(ConfigError::Endpoint);
        }
        let prefix = self.prefix.trim_matches('/');
        if !prefix.is_empty() {
            let ok = prefix.split('/').all(|seg| {
                !seg.is_empty()
                    && seg != "."
                    && seg != ".."
                    && seg
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            });
            if !ok {
                return Err(ConfigError::Prefix);
            }
        }
        Ok(prefix.to_owned())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;

    #[test]
    fn deserialises_with_defaults() {
        let cfg: S3Config = serde_json::from_value(serde_json::json!({
            "endpoint": "https://s3.example", "bucket": "b",
        }))
        .unwrap();
        assert_eq!(cfg, S3Config::new("https://s3.example", "b"));
        assert_eq!(cfg.region, "us-east-1");
        assert!(cfg.path_style);
        assert!(!cfg.allow_http);
        assert!(
            serde_json::from_value::<S3Config>(serde_json::json!({
                "endpoint": "https://s3.example", "bucket": "b", "typo": 1,
            }))
            .is_err()
        );
    }

    /// R-3.5.12: secrets never show in debug output.
    #[test]
    fn secrets_are_redacted() {
        let mut cfg = S3Config::new("https://s3.example", "b");
        cfg.credentials = Some(Credentials {
            access_key_id: "AKIA".to_owned(),
            secret_access_key: Secret::new("topsecret"),
            session_token: Some(Secret::new("tokensecret")),
        });
        let dbg = format!("{cfg:?}");
        assert!(
            !dbg.contains("topsecret") && !dbg.contains("tokensecret"),
            "{dbg}"
        );
        assert!(dbg.contains("<redacted>"));
        assert_eq!(
            cfg.credentials.unwrap().secret_access_key.expose(),
            "topsecret"
        );
    }

    /// R-3.5.12: plain HTTP only when asked for.
    #[test]
    fn validation() {
        let mut cfg = S3Config::new("http://localhost:8333", "b");
        assert_eq!(cfg.validate(), Err(ConfigError::Endpoint));
        cfg.allow_http = true;
        assert_eq!(cfg.validate(), Ok(String::new()));
        cfg.prefix = "/vaults/".to_owned();
        assert_eq!(cfg.validate(), Ok("vaults".to_owned()));
        cfg.prefix = "a/b.c_d-e".to_owned();
        assert_eq!(cfg.validate(), Ok("a/b.c_d-e".to_owned()));
        for bad in ["a//b", "a/../b", "a b", "a/./b"] {
            cfg.prefix = bad.to_owned();
            assert_eq!(cfg.validate(), Err(ConfigError::Prefix), "{bad}");
        }
        cfg.prefix = String::new();
        cfg.endpoint = "ftp://x".to_owned();
        assert_eq!(cfg.validate(), Err(ConfigError::Endpoint));
        cfg.bucket = String::new();
        assert_eq!(cfg.validate(), Err(ConfigError::Bucket));
    }
}
