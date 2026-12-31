//! `cargo xtask mail`: offline checks for moving `sourceorigin.dev` mail. It
//! checks an address inventory, writes manifests of Maildir snapshots, and
//! reconciles one snapshot with another, as
//! `docs/dev/operations/mail-migration.md` describes.

mod inventory;
mod reconcile;
mod snapshot;
#[cfg(test)]
mod tests;

use anyhow::{Result, ensure};
use clap::Subcommand;
use inventory::Inventory;
use reconcile::{Mapping, Report};
use snapshot::Snapshot;
use std::{path::PathBuf, process::ExitCode};

/// The `cargo xtask mail` commands. None of them connects to a mail server.
#[derive(Subcommand)]
pub(crate) enum Mail {
    /// Check an address inventory, then list the mailboxes, aliases and groups
    /// to create, and what happens to each archive folder. Fails, listing every
    /// problem, if an address isn't on the domain, is claimed twice, or
    /// receives mail today without a destination; a group is empty or has a
    /// member that isn't a mailbox; a migration targets something other than
    /// a mailbox; or an archive folder is named twice.
    Inventory {
        /// The inventory, a JSON file.
        inventory: PathBuf,
    },
    /// Write a snapshot's manifest: each folder's messages as SHA-256 digests
    /// and Message-IDs, without their content.
    Manifest {
        /// The snapshot: a directory of Maildir folders, as mbsync writes them
        /// with `SubFolders Verbatim`.
        maildir: PathBuf,
        /// The manifest to write. It must not exist yet.
        #[arg(long)]
        out: PathBuf,
    },
    /// Compare two snapshots and list each message missing from the target,
    /// changed in it, or only in it. Target folders no source folder maps to
    /// are listed but not compared. Fails unless every source message is in
    /// its target folder unchanged and, without `--allow-extra`, those folders
    /// hold nothing else.
    Reconcile {
        /// The source: a snapshot directory or its manifest.
        source: PathBuf,
        /// The target: a snapshot directory or its manifest.
        target: PathBuf,
        /// Map the source's folders to the target's as this inventory's
        /// `migrate` says, leaving out its `keep` folders. Fails if a source
        /// folder is in neither, or the inventory names a folder the source
        /// doesn't have. Without it, each folder maps to the folder of the
        /// same name.
        #[arg(long)]
        inventory: Option<PathBuf>,
        /// Accept messages only in the target, such as mail delivered there
        /// after the source was taken.
        #[arg(long)]
        allow_extra: bool,
        /// Copy each missing message into this new Maildir directory, under its
        /// target folder, ready to upload. Needs a source directory.
        #[arg(long)]
        copy_missing: Option<PathBuf>,
    },
}

impl Mail {
    /// Runs the command, printing its result. Fails if a file can't be read or
    /// written, doesn't parse or fails its checks, or if `--copy-missing` is
    /// given a manifest. Returns `ExitCode::FAILURE` when a reconciliation
    /// finds a difference it doesn't accept.
    pub(crate) fn run(self) -> Result<ExitCode> {
        match self {
            Self::Inventory { inventory } => {
                print!("{}", Inventory::load(&inventory)?);
                Ok(ExitCode::SUCCESS)
            }
            Self::Manifest { maildir, out } => {
                let snapshot = Snapshot::load(&maildir)?;
                snapshot.write_manifest(&out)?;
                println!(
                    "{} folders and {} messages in {}",
                    snapshot.folders.len(),
                    snapshot.messages(),
                    out.display()
                );
                Ok(ExitCode::SUCCESS)
            }
            Self::Reconcile {
                source,
                target,
                inventory,
                allow_extra,
                copy_missing,
            } => {
                ensure!(
                    copy_missing.is_none() || source.is_dir(),
                    "--copy-missing copies from the source's files: pass its snapshot directory, not a manifest"
                );
                let source = Snapshot::load(&source)?;
                let target = Snapshot::load(&target)?;
                let mapping = match inventory {
                    Some(path) => Inventory::load(&path)?.mapping(&source)?,
                    None => Mapping::identity(&source, &target),
                };
                let report = Report::new(&mapping, &source, &target);
                print!("{report}");
                if let Some(directory) = copy_missing {
                    report.copy_missing(&directory)?;
                }
                Ok(if report.passes(allow_extra) {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                })
            }
        }
    }
}
