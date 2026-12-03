// SPDX-License-Identifier: AGPL-3.0-or-later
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
pub mod pdf;
pub mod project;
pub mod query;
pub mod recurrence;
pub(crate) mod search;
pub mod session;
pub mod sync;
pub mod sync_tools;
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

    /// The `.rs` files under `dir`, recursively.
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
            let path = entry.map_or_else(|e| panic!("{e}"), |e| e.path());
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|x| x == "rs") {
                out.push(path);
            }
        }
    }

    /// `make scale` runs vault-core's ignored tests whose name starts with `scale_` (R-3.2.40;
    /// review finding infra#1: a filter on a name nothing enforced let a renamed benchmark drop
    /// out of the gate unnoticed). Every test ignored as a release-build benchmark has that
    /// prefix, every test with the prefix is ignored as one, and there is at least one.
    #[test]
    fn benchmarks_are_named_for_make_scale() {
        // Spelt in parts, so this file holds neither the marker nor a benchmark's name.
        let marker = concat!("#[ignore = \"release-build ", "benchmark: `make scale`\"]");
        let prefix = concat!("fn ", "scale_");
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut found = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{e}"));
            let lines: Vec<&str> = text.lines().map(str::trim).collect();
            for (i, line) in lines.iter().enumerate() {
                let where_ = format!("{}:{}", file.display(), i + 1);
                if *line == marker {
                    let f = lines[i..].iter().find(|l| l.starts_with("fn "));
                    assert!(
                        f.is_some_and(|f| f.starts_with(prefix)),
                        "{where_}: a release-build benchmark's name starts with `scale_`"
                    );
                    found += 1;
                }
                if line.starts_with(prefix) {
                    let attrs = lines[..i].iter().rev().take_while(|l| l.starts_with("#["));
                    assert!(
                        attrs.into_iter().any(|l| *l == marker),
                        "{where_}: a `scale_` test is ignored as a release-build benchmark"
                    );
                }
            }
        }
        assert!(found > 0, "no scale benchmark found for `make scale`");
    }
}
