# Validate by default; database and browser tests remain explicit.
default: validate

# Rust formatting, linting, checks, audits and the auth-service and sourceorigin-web builds.
mod rust 'just/rust.just'

# Web formatting, linting, type checks, the TypeScript SDK's tests and the browser tests.
mod web 'just/web.just'

# Scratch PostgreSQL clusters, database tests, the SQLx query cache and migrations.
mod db 'just/db.just'

# Scratch ClickHouse servers and the tests that need one.
mod analytics 'just/analytics.just'

# auth-service commands with the caller's configuration, and secret generation.
mod auth 'just/auth.just'

# piqueld previews of this worktree, and the infra checks.
mod infra 'just/infra.just'

# The documentation book: `just docs` builds and checks it, `just docs serve` previews it.
mod docs 'just/docs.just'

alias format := fmt
alias preview := infra::preview
alias preview-delete := infra::preview-delete
alias preview-site := infra::preview-site
alias preview-site-delete := infra::preview-site-delete

validate: fmt lint standard unused check test web::test doc doc-test audit

install:
    @pnpm install --frozen-lockfile

# Cargo tools the test, coverage, audit, lint, database and docs recipes use.
# CI installs cargo-dylint, dylint-link, mdBook and lychee at these versions.
[doc("Install the Cargo tools the test, coverage, audit, lint, database and docs recipes use.")]
install-tools: db::install-sqlx
    @cargo install --locked cargo-nextest cargo-llvm-cov cargo-deny cargo-machete cargo-semver-checks
    @cargo install --locked cargo-dylint@6.3.2 dylint-link@6.3.2 mdbook@0.5.4 lychee@0.24.2

# Publish the SDKs: the Rust crates to crates.io, then @sourceorigin/auth to npm,
# skipping versions already published; see docs/dev/releasing.md. `--dry-run`
# packages and builds them without uploading; `--allow-dirty` allows uncommitted
# changes.
[doc("Publish the SDKs: the Rust crates to crates.io, then @sourceorigin/auth to npm.")]
[positional-arguments]
publish *ARGS:
    @cargo xtask publish "$@"

# Release the workspace version from the latest main: publish the SDKs, tag the
# commit, create its GitHub release and close its milestone; see
# docs/dev/releasing.md. `--dry-run` runs the checks and the publish dry run, and
# only prints the other steps and the release notes.
[doc("Release the workspace version from the latest main; see docs/dev/releasing.md.")]
[positional-arguments]
release *ARGS:
    @cargo xtask release "$@"

[doc("The engineering standard's rules, which `cargo xtask standard rules` lists, then SourceOrigin's conventions.")]
standard:
    @cargo xtask standard
    @cargo xtask conventions

[doc("CI's quick checks, for only what changed since the merge base with a branch (origin/main unless named).")]
[positional-arguments]
check-changed *ARGS:
    @cargo xtask check-changed "$@"

# The release auth-service executable.
build: (rust::build "--release")

fmt: rust::fmt web::fmt

fmt-check: rust::fmt-check web::fmt-check

# Warnings fail both linters, like `-D warnings`.
lint: rust::lint web::lint

check: rust::check rust::features web::check

# The published crates on the oldest Rust they support, `rust-version`.
msrv:
    @cargo xtask standard msrv --all-features

# Unused Rust dependencies, and unused web files, exports and dependencies.
unused: rust::unused web::unused

# Extra nextest arguments can select a package or test expression.
[positional-arguments]
test *ARGS='--workspace':
    @cargo nextest run --locked "$@"

# Rustdoc warnings, such as broken or private intra-doc links, fail the build.
doc:
    @RUSTDOCFLAGS='-D warnings' cargo doc --locked --workspace --no-deps

# CI's pushes to main pass `--list`, which compiles the merged doc tests
# without running them; one that can't be merged compiles only when it runs.
# Run the doc tests; extra arguments go to them.
[positional-arguments]
doc-test *ARGS:
    @cargo test --locked --doc --workspace -- "$@"

# The instrumented test build `coverage` runs and `coverage-build` compiles.
llvm_cov := 'cargo llvm-cov nextest --locked --workspace'

# Uses a scratch cluster and ClickHouse unless TEST_DATABASE_URL and
# TEST_ANALYTICS_URL name disposable ones. Builds live in target/llvm-cov-target;
# `cargo llvm-cov report --html` renders the last run, and extra arguments go
# to `cargo llvm-cov nextest`; target/lcov.info has the coverage per line.
# Coverage per crate of every Rust test, database tests included.
[positional-arguments]
coverage *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ -z "${TEST_DATABASE_URL:-}" ]]; then exec just db scratch just coverage "$@"; fi
    if [[ -z "${TEST_ANALYTICS_URL:-}" ]]; then exec just analytics scratch just coverage "$@"; fi
    cargo xtask coverage --run-ignored all --lcov --output-path target/lcov.info "$@"

# CI's pushes to main run it to cache the build without running a test.
# Compile every test `coverage` runs, instrumented, and run none of them.
coverage-build:
    @{{ llvm_cov }} --no-report -E 'none()' --no-tests=pass

# Regenerate tests/sdk-vectors; `just test` fails while the committed files are stale.
sdk-vectors:
    @UPDATE_SDK_VECTORS=1 cargo nextest run --locked -p sourceorigin-crypto --features server --test sdk_vectors

# Regenerate the TypeScript SDK's wire types and shared constants,
# packages/auth/src/protocol.ts, from sourceorigin_common::protocol; `just test`
# fails while the committed file is stale.
[doc("Regenerate packages/auth/src/protocol.ts from sourceorigin_common::protocol.")]
sdk-types:
    @UPDATE_SDK_TYPES=1 cargo nextest run --locked -p sourceorigin-common --lib protocol::typescript

audit: rust::audit web::audit

settle-worktree:
    #!/usr/bin/env bash
    set -euo pipefail
    [[ -f .git ]] || exit 0
    git_dir=$(git rev-parse --absolute-git-dir)
    common=$(git rev-parse --path-format=absolute --git-common-dir)
    [[ "$git_dir" != "$common" ]] || exit 0
    command -v flock >/dev/null || exit 0
    dir=target
    tag="$dir/CACHEDIR.TAG"
    [[ ! -L "$dir" && -f "$tag" && ! -L "$tag" ]] || exit 0
    grep -q '^Signature: 8a477f597d28d172789f06886806bc55' "$tag" || exit 0
    tracked=$(git ls-files -- "$dir")
    [[ -z "$tracked" ]] || exit 0
    for lock in "$dir"/*/.cargo-lock "$dir"/*/*/.cargo-lock; do
        profile=${lock%/*}
        [[ -f "$lock" && ! -L "$lock" && ! -L "$profile" && ! -L "${profile%/*}" ]] || continue
        (
            flock -n 9 || exit 0
            if [[ -e "$profile/.cargo-build-lock" ]]; then
                [[ -f "$profile/.cargo-build-lock" && ! -L "$profile/.cargo-build-lock" ]] || exit 0
                exec 8<"$profile/.cargo-build-lock"
                flock -n 8 || exit 0
            fi
            rm -rf -- "$profile"/{.fingerprint,build,deps,examples,incremental}
        ) 9<"$lock"
    done
