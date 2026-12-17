//! Development tasks for the SourceOrigin workspace, run with `cargo xtask`:
//! publishing the SDKs and releasing a version (see docs/dev/releasing.md),
//! checking the repository against the engineering standard and SourceOrigin's
//! own conventions, measuring the Rust tests' coverage, running CI's checks
//! for what changed, and checking a move of `sourceorigin.dev` mail
//! (see docs/dev/operations/mail-migration.md).

mod ci;
mod conventions;
mod mail;
mod publish;
mod release;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use serde::Deserialize;
use sourceorigin_standard::{CommandExt as _, rules, workspace};
use std::{fs, process::ExitCode};

/// The TypeScript SDK's directory, relative to the workspace root.
const NPM_PACKAGE: &str = "packages/auth";

/// The command line.
#[derive(Parser)]
#[command(about = "Development tasks for the SourceOrigin workspace")]
struct Cli {
    /// The task to run.
    #[command(subcommand)]
    task: Task,
}

/// The development tasks.
#[derive(Subcommand)]
enum Task {
    /// Publish the SDKs: the Rust crates to crates.io, in dependency order, then
    /// `@sourceorigin/auth` to npm. Versions already published are skipped.
    Publish {
        /// Package and build everything without uploading, even versions
        /// already published.
        #[arg(long)]
        dry_run: bool,
        /// Publish from a working tree with uncommitted changes.
        #[arg(long)]
        allow_dirty: bool,
    },
    /// Release the workspace version from the latest main: publish the SDKs,
    /// tag the commit, create its GitHub release and close its milestone.
    Release {
        /// Run the checks and the publish dry run, and only print the other
        /// steps and the release notes.
        #[arg(long)]
        dry_run: bool,
    },
    /// Check the repository against the engineering standard's rules
    /// (`sourceorigin-standard`), or run another of its commands.
    #[command(disable_help_flag = true)]
    Standard {
        /// Nothing, to check; `--fix`, to make the mechanical fixes first; or
        /// another command and its arguments, which `--help` lists.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Run the Rust tests with `cargo llvm-cov nextest`, then print each
    /// crate's covered lines and functions.
    Coverage {
        /// Arguments for `cargo llvm-cov nextest`, such as `--lcov`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Check SourceOrigin's own rules of its Rust code, which the standard
    /// doesn't hold, outside tests.
    Conventions,
    /// Run CI's checks for only what changed since the merge base with `base`,
    /// counting uncommitted and untracked files.
    CheckChanged {
        /// The branch to compare with.
        #[arg(default_value = sourceorigin_standard::check_changed::DEFAULT_BASE)]
        base: String,
    },
    /// Check a move of `sourceorigin.dev` mail, offline: check its address
    /// inventory, write manifests of its Maildir snapshots, and compare one
    /// snapshot with another.
    Mail {
        /// The command to run.
        #[command(subcommand)]
        task: mail::Mail,
    },
}

fn main() -> Result<ExitCode> {
    let workspace = Workspace::current()?;
    match Cli::parse().task {
        Task::Publish {
            dry_run,
            allow_dirty,
        } => publish::Publish {
            workspace: &workspace,
            dry_run,
            allow_dirty,
        }
        .run()
        .map(|()| ExitCode::SUCCESS),
        Task::Release { dry_run } => release::Release::new(&workspace, dry_run)?
            .run()
            .map(|()| ExitCode::SUCCESS),
        Task::Standard { args } => {
            rules::run(workspace.checkout.root(), args).context("run cargo xtask standard")
        }
        Task::Coverage { args } => workspace
            .checkout
            .coverage(args)
            .map(|()| ExitCode::SUCCESS)
            .context("measure the Rust tests' coverage"),
        Task::Conventions => workspace.check_conventions(),
        Task::CheckChanged { base } => ci::CI
            .run(workspace.checkout.root(), &base)
            .context("check what changed since the merge base"),
        Task::Mail { task } => task.run(),
    }
}

/// The checkout `cargo xtask` runs in, which may be one of several worktrees.
struct Workspace {
    /// The checkout, which commands run from and paths are relative to.
    checkout: sourceorigin_standard::Workspace<'static>,
    /// The workspace's crates, as `cargo metadata` describes them.
    packages: Vec<Package>,
}

/// The fields of a crate's `cargo metadata` this reads.
#[derive(Deserialize)]
struct Package {
    /// The crate's name.
    name: String,
    /// Its version.
    version: String,
    /// Its license, if it declares one.
    license: Option<String>,
    /// The registries it may be published to: empty for `publish = false`.
    publish: Option<Vec<String>>,
}

/// The TypeScript SDK's `package.json`, as far as this reads it.
#[derive(Deserialize)]
struct NpmPackage {
    /// The package's name.
    name: String,
    /// Its version.
    version: String,
}

/// The fields of `cargo metadata` this reads.
#[derive(Deserialize)]
struct Metadata {
    /// The workspace's crates.
    packages: Vec<Package>,
}

impl Workspace {
    /// The workspace the command runs in, from `cargo metadata`. Fails if
    /// `cargo metadata` fails or its output doesn't parse.
    fn current() -> Result<Self> {
        let checkout = workspace!();
        let metadata = checkout
            .command("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1", "--locked"])
            .read()?;
        let Metadata { packages } =
            serde_json::from_str(&metadata).context("parse cargo metadata")?;
        Ok(Self { checkout, packages })
    }

    /// The crates published to crates.io: every one without `publish = false`.
    fn published(&self) -> impl Iterator<Item = &Package> {
        self.packages.iter().filter(|package| {
            package
                .publish
                .as_ref()
                .is_none_or(|registries| !registries.is_empty())
        })
    }

    /// The version the published crates share, such as `0.1.0`.
    fn version(&self) -> Result<&str> {
        let mut published = self.published();
        let first = published.next().context("no crate is published")?;
        for package in published {
            ensure!(
                package.version == first.version,
                "{} is at {} but {} at {}: the published crates are released together",
                package.name,
                package.version,
                first.name,
                first.version
            );
        }
        Ok(&first.version)
    }

    /// The TypeScript SDK's name and version, which it is published at: in the
    /// working tree, or at `revision`, such as a release tag.
    fn npm_package(&self, revision: Option<&str>) -> Result<NpmPackage> {
        let path = format!("{NPM_PACKAGE}/package.json");
        let text = match revision {
            None => fs::read_to_string(self.checkout.root().join(&path))
                .with_context(|| format!("read {path}"))?,
            Some(revision) => self.git(&["show", &format!("{revision}:{path}")])?,
        };
        serde_json::from_str(&text).with_context(|| format!("parse {path}"))
    }

    /// Runs git from the workspace root and returns its trimmed output.
    fn git(&self, args: &[&str]) -> Result<String> {
        Ok(self.checkout.command("git").args(args).read()?)
    }
}
