//! Maildir snapshots and their manifests.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sourceorigin_crypto::Digest;
use std::{
    collections::BTreeMap,
    fmt::{self, Display},
    fs,
    path::{Path, PathBuf},
};

/// A folder's name: its path under the snapshot's root, with `/` between
/// levels, such as `Work/Contracts` or `alice@sourceorigin.dev/INBOX`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub(super) struct Folder(String);

impl Folder {
    /// The folder `name` under `parent`.
    pub(super) fn under(parent: &impl Display, name: &Self) -> Self {
        Self(format!("{parent}/{name}"))
    }

    /// The folder's directory under `root`.
    fn path(&self, root: &Path) -> PathBuf {
        self.0
            .split('/')
            .fold(root.to_owned(), |path, level| path.join(level))
    }
}

impl TryFrom<String> for Folder {
    type Error = String;

    /// Fails if a level is empty, as with a leading, trailing or doubled `/`,
    /// or is `.` or `..`.
    fn try_from(name: String) -> Result<Self, String> {
        if name
            .split('/')
            .any(|level| matches!(level, "" | "." | ".."))
        {
            return Err(format!(
                "`{name}` isn't a folder: name it by its levels, separated by single slashes"
            ));
        }
        Ok(Self(name))
    }
}

impl From<Folder> for String {
    fn from(folder: Folder) -> Self {
        folder.0
    }
}

impl Display for Folder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A message, as a reconciliation compares it.
#[derive(Serialize, Deserialize)]
pub(super) struct Message {
    /// The SHA-256 of its bytes, with each CRLF read as LF, in unpadded
    /// base64url.
    pub(super) digest: String,
    /// Its `Message-ID` header, if it has one.
    pub(super) id: Option<String>,
    /// Its file, when read from a Maildir rather than a manifest.
    #[serde(skip)]
    pub(super) file: Option<PathBuf>,
}

impl Message {
    /// The message whose raw bytes are `bytes`, with `file` as where they
    /// came from, or `None` for one built in memory.
    pub(super) fn read(bytes: &[u8], file: Option<PathBuf>) -> Self {
        let mut normalized = Vec::with_capacity(bytes.len());
        for (index, &byte) in bytes.iter().enumerate() {
            if byte != b'\r' || bytes.get(index + 1) != Some(&b'\n') {
                normalized.push(byte);
            }
        }
        let digest = Digest::sha256(&normalized).encoded();
        Self {
            digest,
            id: Self::message_id(&String::from_utf8_lossy(&normalized)),
            file,
        }
    }

    /// The value of the first `Message-ID` header in `text`'s header section,
    /// unfolded.
    fn message_id(text: &str) -> Option<String> {
        let mut value: Option<String> = None;
        for line in text.lines().take_while(|line| !line.is_empty()) {
            match &mut value {
                Some(value) if line.starts_with([' ', '\t']) => value.push_str(line.trim()),
                Some(_) => break,
                None => {
                    if let Some((name, rest)) = line.split_once(':')
                        && name.eq_ignore_ascii_case("message-id")
                    {
                        value = Some(rest.trim().to_owned());
                    }
                }
            }
        }
        value.filter(|value| !value.is_empty())
    }
}

impl Display for Message {
    /// Its Message-ID and the start of its digest.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digest = self.digest.get(..12).unwrap_or(&self.digest);
        match &self.id {
            Some(id) => write!(formatter, "{id} (sha256 {digest})"),
            None => write!(formatter, "no Message-ID (sha256 {digest})"),
        }
    }
}

/// A snapshot of mailboxes: each folder's messages, in digest order.
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Snapshot {
    /// The folders, by name.
    pub(super) folders: BTreeMap<Folder, Vec<Message>>,
}

impl Snapshot {
    /// The snapshot at `path`: a directory of Maildir folders, or a manifest
    /// that [`Self::write_manifest`] wrote. Fails if it can't be read or
    /// parsed, or if the directory is a Maildir folder itself.
    pub(super) fn load(path: &Path) -> Result<Self> {
        if path.is_dir() {
            let mut snapshot = Self::default();
            ensure!(
                !Self::is_folder(path),
                "{} is a Maildir folder: snapshot into a directory of folders, with mbsync's `Inbox` set to <directory>/INBOX",
                path.display()
            );
            snapshot
                .scan(path, path)
                .with_context(|| format!("read the snapshot {}", path.display()))?;
            return Ok(snapshot);
        }
        let text = fs::read_to_string(path)
            .with_context(|| format!("read the manifest {}", path.display()))?;
        serde_json::from_str(&text)
            .with_context(|| format!("parse the manifest {}", path.display()))
    }

    /// Writes the snapshot's manifest to `path`. Fails if `path` exists.
    pub(super) fn write_manifest(&self, path: &Path) -> Result<()> {
        let file = fs::File::create_new(path)
            .with_context(|| format!("create the manifest {}", path.display()))?;
        serde_json::to_writer_pretty(file, self)
            .with_context(|| format!("write the manifest {}", path.display()))
    }

    /// How many messages its folders hold.
    pub(super) fn messages(&self) -> usize {
        self.folders.values().map(Vec::len).sum()
    }

    /// Copies `message`'s file into the `cur` of `folder` under the Maildir
    /// directory `root`, creating the folder if needed, and keeping the file
    /// name and so its flags. Fails if the message was read from a manifest,
    /// or its copy exists.
    pub(super) fn copy(root: &Path, folder: &Folder, message: &Message) -> Result<()> {
        let Some(source) = &message.file else {
            bail!("{message} comes from a manifest, so it can't be copied");
        };
        let directory = folder.path(root);
        for part in ["cur", "new", "tmp"] {
            fs::create_dir_all(directory.join(part))
                .with_context(|| format!("create {}", directory.display()))?;
        }
        let name = source
            .file_name()
            .with_context(|| format!("{} has no file name", source.display()))?;
        let copy = directory.join("cur").join(name);
        let mut reader =
            fs::File::open(source).with_context(|| format!("open {}", source.display()))?;
        let mut writer =
            fs::File::create_new(&copy).with_context(|| format!("create {}", copy.display()))?;
        std::io::copy(&mut reader, &mut writer)
            .with_context(|| format!("copy {} to {}", source.display(), copy.display()))?;
        Ok(())
    }

    /// Whether `directory` is a Maildir folder: it holds `cur` or `new`.
    fn is_folder(directory: &Path) -> bool {
        directory.join("cur").is_dir() || directory.join("new").is_dir()
    }

    /// Adds the folders under `directory`, named from `root`.
    fn scan(&mut self, root: &Path, directory: &Path) -> Result<()> {
        if directory != root && Self::is_folder(directory) {
            let name = directory
                .strip_prefix(root)
                .context("the folder is under the root")?
                .iter()
                .map(|level| level.to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let folder = Folder::try_from(name).map_err(anyhow::Error::msg)?;
            let mut messages = Vec::new();
            for part in ["cur", "new"] {
                let part = directory.join(part);
                if !part.is_dir() {
                    continue;
                }
                for entry in
                    fs::read_dir(&part).with_context(|| format!("list {}", part.display()))?
                {
                    let file = entry
                        .with_context(|| format!("list {}", part.display()))?
                        .path();
                    if file.is_file() {
                        let bytes =
                            fs::read(&file).with_context(|| format!("read {}", file.display()))?;
                        messages.push(Message::read(&bytes, Some(file)));
                    }
                }
            }
            messages.sort_by(|a, b| a.digest.cmp(&b.digest));
            self.folders.insert(folder, messages);
        }
        let mut children = Vec::new();
        for entry in
            fs::read_dir(directory).with_context(|| format!("list {}", directory.display()))?
        {
            let path = entry
                .with_context(|| format!("list {}", directory.display()))?
                .path();
            let maildir_part = path
                .file_name()
                .is_some_and(|name| matches!(name.to_str(), Some("cur" | "new" | "tmp")));
            if path.is_dir() && !maildir_part {
                children.push(path);
            }
        }
        for child in children {
            self.scan(root, &child)?;
        }
        Ok(())
    }
}
