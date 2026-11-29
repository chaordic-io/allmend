//! The core shared by every client (desktop, mobile, web, CLI) and the server: the vault format,
//! the index, queries, merging and sync. It is the only code that reads or writes vault markdown
//! (E12; see `docs/SPEC.md` section 4). Each module is owned by one build step
//! (`docs/proposals/local-core.md` §6, `docs/proposals/sync-server.md` §6).

/// Implements `Serialize` as the type's `Display` text and `Deserialize` through its `FromStr`
/// (the error's `Display` becomes the serde error): the one shape every text-valued core type
/// uses on the wire and in stored JSON.
macro_rules! serde_as_text {
    ($($ty:ty),+ $(,)?) => {$(
        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.collect_str(self)
            }
        }

        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let text = <String as serde::Deserialize>::deserialize(deserializer)?;
                text.parse().map_err(serde::de::Error::custom)
            }
        }
    )+};
}

/// A vault's own folder as a string literal: the one place the name is written, so every path
/// under it is built from it with `concat!` (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md;
/// a later rename is a change of this line). Code outside the macro's reach uses
/// [`paths::VAULT_DIR`].
macro_rules! vault_dir {
    () => {
        ".allmend"
    };
}

pub mod capture;
mod diff;
pub mod format;
pub mod history;
pub mod ids;
pub mod index;
pub mod lint;
pub mod merge;
pub mod model;
pub mod ops;
pub mod paths;
pub mod project;
pub mod query;
pub mod recurrence;
pub(crate) mod search;
pub mod session;
pub mod sync;
pub mod vault;

/// The version of the vault format this build reads and writes (`docs/spec/01-vault-format.md`).
pub const FORMAT_VERSION: u32 = 1;

#[cfg(test)]
mod tests {
    use super::FORMAT_VERSION;

    #[test]
    fn format_version_starts_at_one() {
        assert_eq!(FORMAT_VERSION, 1);
    }
}
