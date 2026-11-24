//! Broken telemetry stops only `serve`: every other command, such as a migration
//! or a break-glass repair, warns and runs with logs on stderr only. `migrate`
//! refuses analytics users of another database than the owner's.

use std::process::{Command, Output};

/// A malformed OTLP endpoint.
const BROKEN: &[(&str, &str)] = &[("OTEL_EXPORTER_OTLP_ENDPOINT", "not a url")];

/// An analytics owner of the `sourceorigin` database, and the same password for
/// every analytics user.
const OWNER: &[(&str, &str)] = &[
    (
        "ANALYTICS_OWNER_URL",
        "http://owner@127.0.0.1:9/sourceorigin",
    ),
    ("ANALYTICS_OWNER_PASSWORD", "env://PASSWORD"),
    ("ANALYTICS_PASSWORD", "env://PASSWORD"),
    ("PASSWORD", "password"),
];

/// Runs `auth-service` with `args`, and nothing in its environment but
/// `variables`.
fn run(args: &[&str], variables: &[(&str, &str)]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_auth-service"))
        .args(args)
        .env_clear()
        .envs(variables.iter().copied())
        .output()
}

/// Asserts that `output` is a failure whose stderr says each of `messages`.
fn assert_fails(output: &Output, messages: &[&str]) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{stderr}");
    for message in messages {
        assert!(stderr.contains(message), "{stderr}");
    }
}

/// `migrate` warns, then goes on to its own work, which fails only for want of
/// a database.
#[test]
fn commands_run_when_export_cannot_start() {
    let output = run(&["migrate"], BROKEN).expect("auth-service runs");
    assert_fails(
        &output,
        &[
            "OTLP export could not start; logging to stderr only",
            "Error: AUTH_DATABASE_URL is required",
        ],
    );
}

/// `serve` refuses to start without the telemetry its alerts read.
#[test]
fn serve_fails_when_export_cannot_start() {
    let output = run(&["serve"], BROKEN).expect("auth-service runs");
    assert_fails(&output, &["Error: could not configure OTLP export"]);
}

/// `migrate` refuses a writer of another database than the owner's, where it
/// would create no table, before touching either database.
#[test]
fn migrate_refuses_a_writer_of_another_database() {
    let writer = [("ANALYTICS_URL", "http://writer@127.0.0.1:9/other")];
    let output = run(&["migrate"], &[OWNER, &writer].concat()).expect("auth-service runs");
    assert_fails(
        &output,
        &["Error: ANALYTICS_URL must name ANALYTICS_OWNER_URL's database"],
    );
}
