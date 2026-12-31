//! The address inventory: every address on the domain, where its mail goes,
//! and what happens to each folder of the archive.

use super::{
    reconcile::Mapping,
    snapshot::{Folder, Snapshot},
};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{self, Display},
    fs,
    path::Path,
};

/// An email address, in lower case.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
struct Address(String);

impl Address {
    /// The part after the `@`.
    fn domain(&self) -> &str {
        self.0.rsplit_once('@').map_or("", |(_, domain)| domain)
    }
}

impl TryFrom<String> for Address {
    type Error = String;

    /// The address `address`, lower-cased. Fails unless it is one local part
    /// and one domain around an `@`, without whitespace.
    fn try_from(address: String) -> Result<Self, String> {
        match address.split_once('@') {
            Some((local, domain))
                if !local.is_empty()
                    && !domain.is_empty()
                    && !domain.contains('@')
                    && !address.contains(char::is_whitespace) =>
            {
                Ok(Self(address.to_lowercase()))
            }
            _ => Err(format!("`{address}` isn't an email address")),
        }
    }
}

impl Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The inventory file, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// The domain that moves, such as `sourceorigin.dev`.
    domain: String,
    /// Every address the domain receives mail at today.
    #[serde(default)]
    current: Vec<Address>,
    /// The mailboxes to create.
    mailboxes: Vec<MailboxEntry>,
    /// The groups to create.
    #[serde(default)]
    groups: Vec<GroupEntry>,
    /// The archive folders that move into a mailbox.
    #[serde(default)]
    migrate: Vec<Migration>,
    /// The archive folders that stay only in the archive.
    #[serde(default)]
    keep: Vec<Folder>,
}

/// A mailbox, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MailboxEntry {
    /// The mailbox's address.
    address: Address,
    /// Other addresses delivered to it.
    #[serde(default)]
    aliases: Vec<Address>,
}

/// A group, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupEntry {
    /// The group's address.
    address: Address,
    /// The mailboxes its mail goes to.
    members: Vec<Address>,
}

/// An archive folder that moves, as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Migration {
    /// The folder in the archive.
    source: Folder,
    /// The mailbox it moves to.
    mailbox: Address,
    /// The folder in that mailbox.
    folder: Folder,
}

/// Where mail to an address goes.
enum Route {
    /// To the mailbox of that address.
    Mailbox,
    /// To another address's mailbox.
    Alias(Address),
    /// To each of these mailboxes.
    Group(Vec<Address>),
}

/// What happens to an archive folder.
enum Disposition {
    /// Its messages move to this target folder.
    Migrate(Folder),
    /// It stays only in the archive.
    Keep,
}

/// A checked inventory: each address has one route, and each archive folder
/// one disposition.
pub(super) struct Inventory {
    /// The domain that moves.
    domain: String,
    /// How many current addresses it lists.
    current: usize,
    /// Every address, with its route.
    routes: BTreeMap<Address, Route>,
    /// Every archive folder it names, with its disposition.
    folders: BTreeMap<Folder, Disposition>,
}

impl Inventory {
    /// Reads and checks the inventory at `path`. Fails if it can't be read or
    /// parsed, or, listing every problem, if an address is off the domain or
    /// claimed twice, a group is empty, a group or migration names something
    /// other than a mailbox, a current address has no route, or a folder is
    /// named twice.
    pub(super) fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("read the inventory {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("check the inventory {}", path.display()))
    }

    /// Parses and checks the inventory `text`, as [`Self::load`] does.
    pub(super) fn parse(text: &str) -> Result<Self> {
        let file: File = serde_json::from_str(text).context("parse the inventory")?;
        let mut problems = Vec::new();
        let mut routes = BTreeMap::new();
        let mut claim = |address: &Address, route: Route, problems: &mut Vec<String>| {
            if address.domain() != file.domain {
                problems.push(format!("{address} isn't on {}", file.domain));
            }
            if routes.insert(address.clone(), route).is_some() {
                problems.push(format!("{address} is claimed more than once"));
            }
        };
        for mailbox in &file.mailboxes {
            claim(&mailbox.address, Route::Mailbox, &mut problems);
            for alias in &mailbox.aliases {
                claim(alias, Route::Alias(mailbox.address.clone()), &mut problems);
            }
        }
        for group in &file.groups {
            claim(
                &group.address,
                Route::Group(group.members.clone()),
                &mut problems,
            );
        }
        let mailboxes: BTreeSet<&Address> = file
            .mailboxes
            .iter()
            .map(|mailbox| &mailbox.address)
            .collect();
        for group in &file.groups {
            if group.members.is_empty() {
                problems.push(format!("the group {} has no members", group.address));
            }
            for member in &group.members {
                if !mailboxes.contains(member) {
                    problems.push(format!(
                        "the group {} has {member} as a member, which isn't a mailbox",
                        group.address
                    ));
                }
            }
        }
        for address in &file.current {
            if !routes.contains_key(address) {
                problems.push(format!(
                    "{address} receives mail today but has no destination"
                ));
            }
        }
        let mut folders = BTreeMap::new();
        let mut name = |folder: &Folder, disposition: Disposition, problems: &mut Vec<String>| {
            if folders.insert(folder.clone(), disposition).is_some() {
                problems.push(format!(
                    "the archive folder {folder} is named more than once"
                ));
            }
        };
        for migration in &file.migrate {
            if !mailboxes.contains(&migration.mailbox) {
                problems.push(format!(
                    "{} moves to {}, which isn't a mailbox",
                    migration.source, migration.mailbox
                ));
            }
            let target = Folder::under(&migration.mailbox, &migration.folder);
            name(
                &migration.source,
                Disposition::Migrate(target),
                &mut problems,
            );
        }
        for folder in &file.keep {
            name(folder, Disposition::Keep, &mut problems);
        }
        if !problems.is_empty() {
            bail!("{} problems:\n  {}", problems.len(), problems.join("\n  "));
        }
        Ok(Self {
            domain: file.domain,
            current: file.current.len(),
            routes,
            folders,
        })
    }

    /// Maps each target folder to the archive folders that move into it.
    /// Fails, listing them, if a folder of `archive` has no disposition, or
    /// the inventory names a folder `archive` doesn't have.
    pub(super) fn mapping(&self, archive: &Snapshot) -> Result<Mapping> {
        let mut problems = Vec::new();
        for folder in archive.folders.keys() {
            if !self.folders.contains_key(folder) {
                problems.push(format!(
                    "the archive folder {folder} is neither migrated nor kept: review it, and add it to `migrate` or `keep`"
                ));
            }
        }
        for folder in self.folders.keys() {
            if !archive.folders.contains_key(folder) {
                problems.push(format!(
                    "the inventory names {folder}, which the archive doesn't have"
                ));
            }
        }
        if !problems.is_empty() {
            bail!("{} problems:\n  {}", problems.len(), problems.join("\n  "));
        }
        let mut mapping: BTreeMap<Folder, BTreeSet<Folder>> = BTreeMap::new();
        for (source, disposition) in &self.folders {
            if let Disposition::Migrate(target) = disposition {
                mapping
                    .entry(target.clone())
                    .or_default()
                    .insert(source.clone());
            }
        }
        Ok(Mapping(mapping))
    }
}

impl Display for Inventory {
    /// What to create, where each address's mail goes, and what happens to
    /// each archive folder.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(formatter, "{}:", self.domain)?;
        for (address, route) in &self.routes {
            match route {
                Route::Mailbox => writeln!(formatter, "  mailbox {address}")?,
                Route::Alias(mailbox) => writeln!(formatter, "  alias   {address} -> {mailbox}")?,
                Route::Group(members) => {
                    let members = members
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(", ");
                    writeln!(formatter, "  group   {address} -> {members}")?;
                }
            }
        }
        writeln!(formatter, "archive folders:")?;
        for (folder, disposition) in &self.folders {
            match disposition {
                Disposition::Migrate(target) => writeln!(formatter, "  {folder} -> {target}")?,
                Disposition::Keep => writeln!(formatter, "  {folder} stays in the archive")?,
            }
        }
        writeln!(
            formatter,
            "{} addresses, each with one destination; the {} current addresses each have one",
            self.routes.len(),
            self.current
        )
    }
}
