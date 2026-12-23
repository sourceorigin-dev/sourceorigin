//! Reconciling one snapshot with another.

use super::snapshot::{Folder, Message, Snapshot};
use anyhow::{Context, Result};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fmt::{self, Display},
    fs,
    path::Path,
};

/// Which source folders each target folder should hold the messages of.
pub(super) struct Mapping(pub(super) BTreeMap<Folder, BTreeSet<Folder>>);

impl Mapping {
    /// Every folder of either snapshot, mapped to the folder of the same name.
    pub(super) fn identity(source: &Snapshot, target: &Snapshot) -> Self {
        Self(
            source
                .folders
                .keys()
                .chain(target.folders.keys())
                .map(|folder| (folder.clone(), BTreeSet::from([folder.clone()])))
                .collect(),
        )
    }
}

/// How one target folder compares with its source folders.
struct FolderReport<'a> {
    /// The target folder.
    target: &'a Folder,
    /// The source folders it should hold the messages of.
    sources: &'a BTreeSet<Folder>,
    /// How many messages the source folders hold.
    in_source: usize,
    /// How many messages the target folder holds.
    in_target: usize,
    /// Source messages the target lacks.
    missing: Vec<&'a Message>,
    /// Source messages whose Message-ID the target holds with other bytes,
    /// each with the target's message.
    changed: Vec<(&'a Message, &'a Message)>,
    /// Target messages no source message matches.
    extra: Vec<&'a Message>,
}

impl<'a> FolderReport<'a> {
    /// Matches the messages of `sources` in `source_snapshot` with those of
    /// `target` in `target_snapshot`, one for one by digest, then pairs a missing message with
    /// an extra one of the same Message-ID as changed.
    fn new(
        target: &'a Folder,
        sources: &'a BTreeSet<Folder>,
        source_snapshot: &'a Snapshot,
        target_snapshot: &'a Snapshot,
    ) -> Self {
        let from_source: Vec<&Message> = sources
            .iter()
            .filter_map(|folder| source_snapshot.folders.get(folder))
            .flatten()
            .collect();
        let in_target = target_snapshot
            .folders
            .get(target)
            .map_or(&[][..], Vec::as_slice);
        let mut unmatched: HashMap<&str, Vec<&Message>> = HashMap::new();
        for message in in_target {
            unmatched.entry(&message.digest).or_default().push(message);
        }
        let mut missing = Vec::new();
        for message in &from_source {
            if unmatched
                .get_mut(message.digest.as_str())
                .and_then(Vec::pop)
                .is_none()
            {
                missing.push(*message);
            }
        }
        let mut extra: Vec<&Message> = unmatched.into_values().flatten().collect();
        extra.sort_by(|a, b| a.digest.cmp(&b.digest));
        let mut changed = Vec::new();
        missing.retain(|message| {
            let Some(id) = &message.id else {
                return true;
            };
            let Some(index) = extra.iter().position(|other| other.id.as_ref() == Some(id)) else {
                return true;
            };
            changed.push((*message, extra.remove(index)));
            false
        });
        Self {
            target,
            sources,
            in_source: from_source.len(),
            in_target: in_target.len(),
            missing,
            changed,
            extra,
        }
    }
}

/// How a target snapshot compares with a source snapshot, folder by folder.
pub(super) struct Report<'a> {
    /// Each target folder the mapping names.
    folders: Vec<FolderReport<'a>>,
    /// The target's folders the mapping doesn't name, which aren't compared.
    unmapped: Vec<&'a Folder>,
}

impl<'a> Report<'a> {
    /// Compares `target` with `source`, as `mapping` maps their folders.
    pub(super) fn new(mapping: &'a Mapping, source: &'a Snapshot, target: &'a Snapshot) -> Self {
        Self {
            folders: mapping
                .0
                .iter()
                .map(|(folder, sources)| FolderReport::new(folder, sources, source, target))
                .collect(),
            unmapped: target
                .folders
                .keys()
                .filter(|folder| !mapping.0.contains_key(*folder))
                .collect(),
        }
    }

    /// Whether every source message is in its target folder unchanged and,
    /// unless `allow_extra`, the compared target folders hold nothing else.
    pub(super) fn passes(&self, allow_extra: bool) -> bool {
        self.folders.iter().all(|folder| {
            folder.missing.is_empty()
                && folder.changed.is_empty()
                && (allow_extra || folder.extra.is_empty())
        })
    }

    /// Copies each missing message into the new Maildir directory `root`,
    /// under its target folder, then prints how many it copied. Fails if
    /// `root` exists, or a message can't be copied.
    pub(super) fn copy_missing(&self, root: &Path) -> Result<()> {
        fs::create_dir(root).with_context(|| format!("create {}", root.display()))?;
        let mut copied = 0;
        for folder in &self.folders {
            for message in &folder.missing {
                Snapshot::copy(root, folder.target, message)?;
                copied += 1;
            }
        }
        println!("copied {copied} missing messages to {}", root.display());
        Ok(())
    }
}

impl Display for Report<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (mut missing, mut changed, mut extra) = (0, 0, 0);
        for folder in &self.folders {
            let sources = folder
                .sources
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                formatter,
                "{} <- {sources}: {} in source, {} in target",
                folder.target, folder.in_source, folder.in_target
            )?;
            for message in &folder.missing {
                writeln!(formatter, "  missing {message}")?;
            }
            for (message, other) in &folder.changed {
                writeln!(formatter, "  changed {message}, now {other}")?;
            }
            for message in &folder.extra {
                writeln!(formatter, "  extra {message}")?;
            }
            missing += folder.missing.len();
            changed += folder.changed.len();
            extra += folder.extra.len();
        }
        for folder in &self.unmapped {
            writeln!(
                formatter,
                "{folder}: not compared, as no source folder maps to it"
            )?;
        }
        writeln!(
            formatter,
            "{} folders compared: {missing} missing, {changed} changed, {extra} extra",
            self.folders.len()
        )
    }
}
