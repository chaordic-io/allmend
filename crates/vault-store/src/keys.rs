// SPDX-License-Identifier: AGPL-3.0-or-later
//! Object keys of the vault store layout (`docs/spec/05-server.md` "Vault store layout").
//!
//! ```text
//! <prefix>/<vault-id>/vault.json
//! <prefix>/<vault-id>/blobs/<sha256>
//! <prefix>/<vault-id>/log/<rev, 12 digits>.json
//! <prefix>/<vault-id>/snapshots/<rev, 12 digits>.json
//! <prefix>/<vault-id>/trash/<sha256>              (GC, R-3.5.9)
//! <prefix>/<vault-id>/gc/lease/<epoch, 12 digits>.json (GC lease, R-3.5.10)
//! <prefix>/.probe/<random>                         (conditional-write probe, R-3.5.8)
//! ```

use object_store::path::Path;

use crate::model::{BlobHash, Rev, VaultId};

/// The 12-digit, zero-padded spelling of a revision: lexicographic order is numeric order
/// (R-3.5.5).
#[must_use]
pub fn rev_name(rev: Rev) -> String {
    format!("{:012}", rev.get())
}

/// Parses `<12 digits>.json` back to a revision. Anything else is `None`.
#[must_use]
pub fn parse_rev_file(name: &str) -> Option<Rev> {
    let digits = name.strip_suffix(".json")?;
    if digits.len() != 12 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Rev::new(digits.parse().ok()?).ok()
}

/// The keys of one vault.
#[derive(Debug, Clone)]
pub(crate) struct VaultKeys {
    root: String,
}

impl VaultKeys {
    pub(crate) fn new(prefix: &str, vault: &VaultId) -> Self {
        Self {
            root: join(prefix, vault.as_str()),
        }
    }

    fn key(&self, rest: &str) -> Path {
        Path::from(format!("{}/{rest}", self.root))
    }

    /// Everything of the vault: the prefix every key above starts with.
    pub(crate) fn root_dir(&self) -> Path {
        Path::from(self.root.as_str())
    }

    pub(crate) fn meta(&self) -> Path {
        self.key("vault.json")
    }

    pub(crate) fn blobs_dir(&self) -> Path {
        self.key("blobs")
    }

    pub(crate) fn blob(&self, hash: &BlobHash) -> Path {
        self.key(&format!("blobs/{hash}"))
    }

    pub(crate) fn trash_dir(&self) -> Path {
        self.key("trash")
    }

    pub(crate) fn trash(&self, hash: &BlobHash) -> Path {
        self.key(&format!("trash/{hash}"))
    }

    pub(crate) fn log_dir(&self) -> Path {
        self.key("log")
    }

    pub(crate) fn log(&self, rev: Rev) -> Path {
        self.key(&format!("log/{}.json", rev_name(rev)))
    }

    pub(crate) fn snapshots_dir(&self) -> Path {
        self.key("snapshots")
    }

    pub(crate) fn snapshot(&self, rev: Rev) -> Path {
        self.key(&format!("snapshots/{}.json", rev_name(rev)))
    }

    pub(crate) fn leases_dir(&self) -> Path {
        self.key("gc/lease")
    }

    pub(crate) fn lease(&self, epoch: Rev) -> Path {
        self.key(&format!("gc/lease/{}.json", rev_name(epoch)))
    }
}

/// The probe key under the store's prefix.
pub(crate) fn probe(prefix: &str, nonce: u64) -> Path {
    Path::from(join(prefix, &format!(".probe/{nonce:016x}")))
}

fn join(prefix: &str, rest: &str) -> String {
    if prefix.is_empty() {
        rest.to_owned()
    } else {
        format!("{prefix}/{rest}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // tests: a panic is the failure report
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn layout() {
        let vault: VaultId = "v1".parse().unwrap();
        let k = VaultKeys::new("vaults", &vault);
        let hash = BlobHash::of(b"x");
        let rev = Rev::new(42).unwrap();
        assert_eq!(k.meta().as_ref(), "vaults/v1/vault.json");
        assert_eq!(k.blob(&hash).as_ref(), format!("vaults/v1/blobs/{hash}"));
        assert_eq!(k.trash(&hash).as_ref(), format!("vaults/v1/trash/{hash}"));
        assert_eq!(k.log(rev).as_ref(), "vaults/v1/log/000000000042.json");
        assert_eq!(
            k.snapshot(rev).as_ref(),
            "vaults/v1/snapshots/000000000042.json"
        );
        assert_eq!(
            k.lease(rev).as_ref(),
            "vaults/v1/gc/lease/000000000042.json"
        );
        assert_eq!(k.blobs_dir().as_ref(), "vaults/v1/blobs");
        assert_eq!(k.trash_dir().as_ref(), "vaults/v1/trash");
        assert_eq!(k.log_dir().as_ref(), "vaults/v1/log");
        assert_eq!(k.snapshots_dir().as_ref(), "vaults/v1/snapshots");
        assert_eq!(k.leases_dir().as_ref(), "vaults/v1/gc/lease");
        assert_eq!(VaultKeys::new("", &vault).meta().as_ref(), "v1/vault.json");
        assert_eq!(probe("a/b", 255).as_ref(), "a/b/.probe/00000000000000ff");
        assert_eq!(probe("", 1).as_ref(), ".probe/0000000000000001");
    }

    #[test]
    fn rev_file_parsing_is_strict() {
        assert_eq!(
            parse_rev_file("000000000042.json"),
            Some(Rev::new(42).unwrap())
        );
        assert_eq!(parse_rev_file("999999999999.json"), Some(Rev::MAX));
        for bad in [
            "42.json",
            "000000000042",
            "000000000042.JSON",
            "00000000004a.json",
            "0000000000042.json",
            "+00000000042.json",
        ] {
            assert_eq!(parse_rev_file(bad), None, "{bad}");
        }
    }

    proptest! {
        /// R-3.5.5: the 12-digit names parse back and sort like the numbers.
        #[test]
        fn rev_names_round_trip_and_sort_numerically(
            a in 0..=Rev::MAX.get(), b in 0..=Rev::MAX.get()
        ) {
            let (ra, rb) = (Rev::new(a).unwrap(), Rev::new(b).unwrap());
            let (na, nb) = (rev_name(ra), rev_name(rb));
            prop_assert_eq!(na.len(), 12);
            prop_assert_eq!(parse_rev_file(&format!("{na}.json")), Some(ra));
            prop_assert_eq!(na.cmp(&nb), a.cmp(&b));
            // Also as whole keys, which is what start-after compares.
            let vault: VaultId = "v".parse().unwrap();
            let k = VaultKeys::new("p", &vault);
            prop_assert_eq!(k.log(ra).as_ref().cmp(k.log(rb).as_ref()), a.cmp(&b));
        }
    }
}
