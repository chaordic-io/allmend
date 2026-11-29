//! The `allmend-server` binary (`docs/spec/05-server.md`): `allmend-server serve` and `allmend-server migrate`.

fn main() -> std::process::ExitCode {
    allmend_server::cli::main()
}
