// SPDX-License-Identifier: AGPL-3.0-or-later
//! The `allmend-server` binary (`docs/spec/05-server.md`): `allmend-server serve` and `allmend-server migrate`.

fn main() -> std::process::ExitCode {
    allmend_server::cli::main()
}
