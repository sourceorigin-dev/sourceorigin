use super::{
    inventory::Inventory,
    reconcile::{Mapping, Report},
    snapshot::{Folder, Message, Snapshot},
};

/// A message with `id` as its Message-ID and `body` as its body.
fn message(id: &str, body: &str) -> Message {
    Message::read(
        format!("Message-ID: <{id}>\nSubject: synthetic\n\n{body}\n").as_bytes(),
        None,
    )
}

/// A folder named `name`.
fn folder(name: &str) -> Folder {
    Folder::try_from(name.to_owned()).expect("the name is a folder")
}

/// A snapshot holding `messages` in each named folder.
fn snapshot(folders: Vec<(&str, Vec<Message>)>) -> Snapshot {
    Snapshot {
        folders: folders
            .into_iter()
            .map(|(name, messages)| (folder(name), messages))
            .collect(),
    }
}

/// A message matches its copy with CRLF line endings, a duplicate matches only
/// one copy, and a missing message with an extra one of its Message-ID is
/// changed.
#[test]
fn reconcile_matches_each_message_once() {
    let crlf = Message::read(
        b"Message-ID: <a@test>\r\nSubject: synthetic\r\n\r\nsame\r\n",
        None,
    );
    let source = snapshot(vec![(
        "INBOX",
        vec![
            message("a@test", "same"),
            message("b@test", "original"),
            message("dup@test", "twice"),
            message("dup@test", "twice"),
        ],
    )]);
    let target = snapshot(vec![(
        "INBOX",
        vec![
            crlf,
            message("b@test", "rewritten"),
            message("dup@test", "twice"),
            message("new@test", "late"),
        ],
    )]);
    let mapping = Mapping::identity(&source, &target);
    let report = Report::new(&mapping, &source, &target);
    let text = report.to_string();
    assert!(
        text.contains("INBOX <- INBOX: 4 in source, 4 in target"),
        "{text}"
    );
    assert!(text.contains("  missing <dup@test>"), "{text}");
    assert!(text.contains("  changed <b@test>"), "{text}");
    assert!(text.contains("  extra <new@test>"), "{text}");
    assert!(
        text.ends_with("1 folders compared: 1 missing, 1 changed, 1 extra\n"),
        "{text}"
    );
    assert!(!report.passes(true));
}

/// The inventory lists every problem at once.
#[test]
fn inventory_lists_every_problem() {
    let error = Inventory::parse(
        r#"{
            "domain": "sourceorigin.dev",
            "current": ["alice@sourceorigin.dev", "contact@sourceorigin.dev"],
            "mailboxes": [
                {"address": "Alice@sourceorigin.dev", "aliases": ["security@sourceorigin.dev"]},
                {"address": "bob@example.com"}
            ],
            "groups": [{"address": "security@sourceorigin.dev", "members": ["carol@sourceorigin.dev"]}],
            "migrate": [{"source": "Work", "mailbox": "dave@sourceorigin.dev", "folder": "Archive"}],
            "keep": ["Work"]
        }"#,
    )
    .err()
    .expect("the inventory has problems");
    assert_eq!(
        format!("{error:#}"),
        "6 problems:\n  \
         bob@example.com isn't on sourceorigin.dev\n  \
         security@sourceorigin.dev is claimed more than once\n  \
         the group security@sourceorigin.dev has carol@sourceorigin.dev as a member, which isn't a mailbox\n  \
         contact@sourceorigin.dev receives mail today but has no destination\n  \
         Work moves to dave@sourceorigin.dev, which isn't a mailbox\n  \
         the archive folder Work is named more than once"
    );
}

/// Each reviewed archive folder maps into its mailbox, and a folder nobody
/// reviewed stops the reconciliation.
#[test]
fn inventory_maps_only_reviewed_folders() {
    let inventory = Inventory::parse(
        r#"{
            "domain": "sourceorigin.dev",
            "mailboxes": [{"address": "alice@sourceorigin.dev"}],
            "migrate": [
                {"source": "Work", "mailbox": "alice@sourceorigin.dev", "folder": "Archive"},
                {"source": "Work/Contracts", "mailbox": "alice@sourceorigin.dev", "folder": "Archive"}
            ],
            "keep": ["INBOX"]
        }"#,
    )
    .expect("the inventory is sound");
    let reviewed = snapshot(vec![
        ("INBOX", vec![]),
        ("Work", vec![]),
        ("Work/Contracts", vec![]),
    ]);
    let mapping = inventory
        .mapping(&reviewed)
        .expect("every folder is reviewed");
    let sources: Vec<(String, Vec<String>)> = mapping
        .0
        .iter()
        .map(|(target, sources)| {
            (
                target.to_string(),
                sources.iter().map(ToString::to_string).collect(),
            )
        })
        .collect();
    assert_eq!(
        sources,
        [(
            "alice@sourceorigin.dev/Archive".to_owned(),
            vec!["Work".to_owned(), "Work/Contracts".to_owned()]
        )]
    );
    let unreviewed = snapshot(vec![("INBOX", vec![]), ("Personal", vec![])]);
    let error = inventory
        .mapping(&unreviewed)
        .err()
        .expect("Personal wasn't reviewed");
    let text = error.to_string();
    assert!(
        text.contains("the archive folder Personal is neither migrated nor kept"),
        "{text}"
    );
    assert!(
        text.contains("the inventory names Work, which the archive doesn't have"),
        "{text}"
    );
}
