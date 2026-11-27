//! The `vaultd` binary (`docs/spec/05-server.md`): `vaultd serve` and `vaultd migrate`.

fn main() -> std::process::ExitCode {
    vaultd::cli::main()
}
