//! Broken telemetry stops `serve`, and `migrate`, which sets analytics up:
//! every other command, such as a break-glass repair, warns and runs with logs
//! on stderr only. `migrate` also refuses analytics users of another database
//! than the owner's.

use std::process::{Command, Output};

/// A malformed analytics database URL, which telemetry is exported to.
const BROKEN: &[(&str, &str)] = &[
    ("ANALYTICS_URL", "not a url"),
    ("ANALYTICS_PASSWORD", "env://PASSWORD"),
    ("PASSWORD", "password"),
];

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

/// `keys list` warns, then goes on to its own work, which fails only for want
/// of a database.
#[test]
fn commands_run_when_export_cannot_start() {
    let output = run(&["keys", "list"], BROKEN).expect("auth-service runs");
    assert_fails(
        &output,
        &[
            "telemetry export could not start; logging to stderr only",
            "Error: AUTH_DATABASE_URL is required",
        ],
    );
}

/// `migrate` refuses to run without the analytics it sets up, before
/// touching the database.
#[test]
fn migrate_fails_when_analytics_is_malformed() {
    let output = run(&["migrate"], BROKEN).expect("auth-service runs");
    assert_fails(&output, &["Error: ANALYTICS_URL must be"]);
}

/// `serve` refuses to start without the telemetry its alerts read.
#[test]
fn serve_fails_when_export_cannot_start() {
    let output = run(&["serve"], BROKEN).expect("auth-service runs");
    assert_fails(&output, &["Error: ANALYTICS_URL must be"]);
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
