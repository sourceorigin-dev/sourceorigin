//! Authentication service and its administrative CLI.
use auth_service::Cli;
use clap::Parser;
use std::process::ExitCode;

/// The stack of each of the runtime's threads, in bytes: Rust's default, set here
/// so `RUST_MIN_STACK`, which `.cargo/config.toml` raises for tests, never
/// changes what a page's view may use under `cargo run`.
const THREAD_STACK: usize = 2 * 1024 * 1024;

/// Runs the selected command; see [`Cli`]. Once it ends, the process exits
/// without waiting for blocking work still running, such as a DNS lookup: a
/// command bounds its own shutdown, and dropping the runtime would wait for that
/// work forever.
fn main() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(THREAD_STACK)
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: could not start the async runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    let code = runtime.block_on(Cli::parse().run());
    runtime.shutdown_background();
    code
}
