// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * The product's name (docs/decisions/2026-11-29-the-product-is-renamed-to-allmend.md).
 * A name, so it is the same in every locale.
 */
export const PRODUCT_NAME = "Allmend";
/** The command-line program's name, which people type; a name, never translated. */
export const CLI_NAME = "allmend";

/**
 * The help page "Using Allmend with Dropbox, Syncthing, iCloud Drive, OneDrive or git"
 * (R-3.6.144), in the repository as R-3.6.140's is: the sync notice links to it (R-3.6.141).
 */
export const SYNC_HELP_URL = "https://github.com/chaordic-io/allmend/blob/main/docs/help/using-allmend-with-sync-tools.md";

/**
 * Where Allmend's source code is: the repository in the crates' and the app's package metadata
 * (Cargo.toml `repository`, app/package.json), which Settings → About links to and the macOS
 * About box names (R-3.6.145; AGPL-3.0 §5(d) and §13). A test keeps the three the same.
 */
export const REPOSITORY_URL = "https://github.com/chaordic-io/allmend";

/** A hosted sync server the app offers by name (docs/proposals/app-sync.md §3.16). */
export interface HostedServer {
  /** Its name on the sign-in's first door: a name, the same in every locale. */
  readonly name: string;
  /** Its address. */
  readonly server: string;
}

/**
 * The hosted server the sign-in offers beside "Your own server" (R-3.6.173; app-sync §3.16,
 * §Q17 (a)): configuration, never a second code path. None yet: the hosted service does not run,
 * so the sign-in asks for an address only, as it would with this unset in any build.
 */
export const CLOUD: HostedServer | null = null;
