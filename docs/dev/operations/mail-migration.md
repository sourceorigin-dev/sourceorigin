# Moving sourceorigin.dev mail

This runbook moves `sourceorigin.dev`'s mailboxes from Fastmail to SourceOrigin's
own Stalwart server, and rolls back if the move goes wrong. People keep writing
to the same addresses throughout, and no message is lost on either side.

Each step ends with a check you can run. `cargo xtask mail` runs the checks
offline, on snapshots of the mailboxes, so they never touch a mail server
themselves.

> **Not yet:** the move waits on the gates in
> [before you start](#before-you-start), which
> [issue #976](https://github.com/sourceorigin-dev/sourceorigin/issues/976)
> tracks, and on the owner's decision. Until then, rehearse it with
> [synthetic mail](#rehearse-with-synthetic-mail).

## What moves

- Only `sourceorigin.dev` moves. Other domains, personal mail and piqueld's
  agent mail stay where they are.
- Origin Auth keeps sending through Resend: verification, recovery and security
  alerts don't depend on the mail server (see [email](email.md)). Keep every
  DNS record Resend lists.
- From Fastmail's account, only work mail that someone reviewed moves. The
  account mixes work and personal mail, so the rest stays in a frozen
  archive, which the move never changes.

## Before you start

Every gate below must be done and verified together, on the trial domain,
before the owner decides on the move:

1. Phone and desktop clients sign in with Origin Auth and read mail (#972).
2. Native apps register and sign in through OAuth on a real device (#44, #276,
   #969).
3. Access is limited to eligible accounts with passkeys (#968). Role names are
   protected (#967). Mailboxes and groups are provisioned before first
   sign-in, and removed on demotion (#970).
4. External delivery, filtering and encrypted backups work, and a restore was
   rehearsed (#975). TCP ports reach Stalwart with the sender's IP
   (PQD-306).
5. Security and contact mail reach the right administrators (#973), and
   support mail its mailbox (#974, #472).
6. Mail keeps its exact bytes when appended to Stalwart over IMAP and read
   back: the [synthetic rehearsal](#rehearse-with-synthetic-mail) passes
   against the trial server.
7. The trial records how an operator reads and writes each mailbox over IMAP
   for this runbook, such as an app password per mailbox.

You also need:

- [isync](https://isync.sourceforge.io/) 1.4 or later, whose `mbsync` takes
  the snapshots and uploads.
- This repository, for `cargo xtask mail`.
- A private working directory on an encrypted disk, outside the repository.
  The snapshots, manifests and inventory describe people's mail: never commit
  them or attach them to an issue or a pull request.

The examples below work in `~/mail-move`.

## 1. Write the address inventory

List every address `sourceorigin.dev` receives mail at today, and where each
goes after the move, in `~/mail-move/inventory.json`:

```json
{
  "domain": "sourceorigin.dev",
  "current": ["alice@sourceorigin.dev", "contact@sourceorigin.dev", "security@sourceorigin.dev"],
  "mailboxes": [
    {"address": "alice@sourceorigin.dev", "aliases": ["contact@sourceorigin.dev"]},
    {"address": "bob@sourceorigin.dev"}
  ],
  "groups": [
    {"address": "security@sourceorigin.dev", "members": ["alice@sourceorigin.dev", "bob@sourceorigin.dev"]}
  ],
  "migrate": [
    {"source": "Work", "mailbox": "alice@sourceorigin.dev", "folder": "Fastmail/Work"}
  ],
  "keep": ["INBOX", "Sent", "Drafts", "Spam", "Trash", "Personal"]
}
```

- `current` lists every address Fastmail accepts for the domain today: each
  user, alias and catch-all target in Fastmail's **Domains** and
  **Aliases** settings.
- `mailboxes` lists the mailboxes to create, each with its aliases.
- `groups` lists the shared addresses, each delivered to its member mailboxes.
- `migrate` and `keep` decide each archive folder's fate, in
  [step 2](#2-review-and-freeze-the-archive).

Check it:

```console
cargo xtask mail inventory ~/mail-move/inventory.json
```

The command lists each address with its destination, and each archive folder
with its fate. It fails, listing every problem, if an address is off the
domain or claimed twice, a group member isn't a mailbox, or a current address
has no destination.

## 2. Review and freeze the archive

1. In Fastmail, sort the work mail of each mixed folder into folders of its
   own, such as `Work`. **Copy** the messages: never move or delete one, so the
   archive still holds everything.
2. Add every folder to the inventory: to `migrate`, with the mailbox and
   folder it moves to, or to `keep`, to leave it only in the archive. Several
   folders may move into the same target folder.
3. Snapshot the whole account into a new directory. In `~/.mbsyncrc`:

   ```text
   IMAPAccount fastmail
   Host imap.fastmail.com
   User <your Fastmail login>
   PassCmd "cat ~/mail-move/fastmail-app-password"
   TLSType IMAPS

   IMAPStore fastmail
   Account fastmail

   MaildirStore archive
   Path ~/mail-move/archive/
   Inbox ~/mail-move/archive/INBOX
   SubFolders Verbatim

   Channel archive
   Far :fastmail:
   Near :archive:
   Patterns *
   Create Near
   Sync Pull
   Expunge None
   Remove None
   SyncState *
   ```

   Create an app password limited to IMAP in Fastmail's **Privacy &
   Security** settings for it. The channel only pulls, so it never changes
   Fastmail. Then:

   ```console
   mbsync archive
   ```

4. Write the archive's manifest, which records every message's digest so later
   steps can prove nothing was lost:

   ```console
   cargo xtask mail manifest ~/mail-move/archive --out ~/mail-move/archive.json
   ```

5. Check that the inventory decides every folder, and see what will move:

   ```console
   cargo xtask mail reconcile ~/mail-move/archive ~/mail-move/empty --inventory ~/mail-move/inventory.json --copy-missing ~/mail-move/staged
   ```

   `~/mail-move/empty` is an empty directory. The command fails if a folder of
   the archive is neither migrated nor kept, or the inventory names a folder
   the archive doesn't have. Otherwise it lists every message as missing,
   since the mailboxes are still empty, exits with failure for that reason,
   and copies the messages to `~/mail-move/staged/<mailbox>/<folder>`, ready
   to upload.

From here on, change nothing in Fastmail. Keep the archive directory and its
manifest, encrypted, apart from Stalwart's backups: with the Fastmail account
itself, they are the way back to the mail that doesn't depend on Stalwart or
Origin Auth.

## 3. Create the mailboxes

Create each mailbox, alias and group that `cargo xtask mail inventory` lists,
through the provisioning #970 adds. Then check that each one exists, and that
each mailbox's owner can sign in to it.

## 4. Copy the reviewed mail and verify it

1. Upload each mailbox's staged folders. For each mailbox, add a store and a
   channel to `~/.mbsyncrc`, with the credentials the trial recorded:

   ```text
   IMAPAccount alice
   Host <Stalwart's IMAP host>
   User alice@sourceorigin.dev
   PassCmd "cat ~/mail-move/alice-password"
   TLSType IMAPS

   IMAPStore alice
   Account alice

   MaildirStore alice-staged
   Path ~/mail-move/staged/alice@sourceorigin.dev/
   SubFolders Verbatim

   Channel alice-upload
   Far :alice:
   Near :alice-staged:
   Patterns *
   Create Far
   Sync Push
   Expunge None
   Remove None
   SyncState *
   ```

   ```console
   mbsync alice-upload
   ```

2. Snapshot every mailbox into a new directory, one subdirectory per mailbox,
   such as `~/mail-move/stalwart/alice@sourceorigin.dev`, with a `Sync Pull`
   channel like the archive's.
3. Reconcile the snapshot with the archive:

   ```console
   cargo xtask mail reconcile ~/mail-move/archive.json ~/mail-move/stalwart --inventory ~/mail-move/inventory.json
   ```

   It passes when each target folder holds exactly the messages of the archive
   folders that move into it, byte for byte. It lists each message that is
   `missing`, `changed` (the same Message-ID with other bytes) or `extra`
   (such as personal mail that should have stayed), and the folders no archive
   folder maps to, which it doesn't compare.
4. Open a sample of the moved messages in webmail and on a phone, with
   attachments, and check that they read as they did in Fastmail.

## 5. Switch the MX records

1. Record every mail-related record of the domain, with its TTL, from its
   authoritative server:

   ```console
   for name in sourceorigin.dev _dmarc.sourceorigin.dev fm1._domainkey.sourceorigin.dev fm2._domainkey.sourceorigin.dev fm3._domainkey.sourceorigin.dev; do
     for type in MX TXT CNAME; do
       dig +noall +answer @<authoritative server> "$name" "$type"
     done
   done > ~/mail-move/dns-before.txt
   ```

   Add the SRV and autoconfiguration names the domain uses. This file is the
   rollback's target.
2. Lower the MX records' TTL to 300 seconds, then wait for the old TTL to pass.
3. Add Stalwart's DKIM record and its sending IPs to the SPF record, keeping
   Resend's records and Fastmail's DKIM records.
4. Repeat [step 4](#4-copy-the-reviewed-mail-and-verify-it)'s snapshot, then
   write its manifest, the state of Stalwart before it receives any mail:

   ```console
   cargo xtask mail manifest ~/mail-move/stalwart-switch --out ~/mail-move/stalwart-switch.json
   ```

5. Point the MX records at Stalwart.
6. Send a message from outside to every address in the inventory, and check
   that each arrives where the inventory says.
7. Send a message from each mailbox to an outside address, and check that its
   `Authentication-Results` header reads `spf=pass`, `dkim=pass` and
   `dmarc=pass`.
8. Trigger an Origin Auth email, such as a verification code, and check that
   it still arrives with `dkim=pass` and `dmarc=pass`.

## 6. Reconcile late mail

Senders with the old MX cached, and queues retrying, keep delivering to
Fastmail for days. Leave the domain set up in Fastmail, and once a day for at
least a week:

1. Snapshot Fastmail into a new directory, such as `~/mail-move/fastmail-<date>`.
2. List what arrived since the freeze, and copy it out:

   ```console
   cargo xtask mail reconcile ~/mail-move/fastmail-<date> ~/mail-move/archive.json --copy-missing ~/mail-move/late-<date>
   ```

   The command exits with failure while there is late mail.
3. Remove from the copy what isn't work mail, then upload the rest to the
   mailbox each message was addressed to, as in
   [step 4](#4-copy-the-reviewed-mail-and-verify-it).
4. Check that the archive is intact:

   ```console
   cargo xtask mail reconcile ~/mail-move/archive.json ~/mail-move/fastmail-<date> --allow-extra
   ```

   It passes when every frozen message is still in Fastmail, unchanged.

## Roll back

Roll back if mail goes missing, or a gate fails after the switch.

1. Restore the MX records in `~/mail-move/dns-before.txt`.
2. Snapshot every Stalwart mailbox into a new directory, then copy out the mail
   Stalwart accepted since the switch:

   ```console
   cargo xtask mail reconcile ~/mail-move/stalwart-now ~/mail-move/stalwart-switch.json --copy-missing ~/mail-move/rollback
   ```

   The copy holds each new message under `<mailbox>/<folder>`.
3. Upload the copy to Fastmail, under a folder of its own, with a channel whose
   `Far` is `:fastmail:Stalwart/` and whose `Near` is `~/mail-move/rollback`,
   with `Sync Push`, `Create Far`, `Expunge None` and `Remove None`. Use the
   hierarchy separator `mbsync -l` shows for Fastmail.
4. Pull the same folder back into a new directory with a `Sync Pull` channel,
   and check it holds every message:

   ```console
   cargo xtask mail reconcile ~/mail-move/rollback ~/mail-move/fastmail-rollback-check
   ```

5. Until the MX TTL and a week of retries pass, repeat steps 2 to 4 daily, with
   the latest snapshot's manifest in place of `stalwart-switch.json`.

The archive stays as it is throughout: check it as in
[step 6](#6-reconcile-late-mail).

## Retire Fastmail

Only on the owner's decision, after a week without late mail:

1. Check the archive is intact one last time, as in
   [step 6](#6-reconcile-late-mail).
2. Remove the domain from Fastmail, then its DKIM records from DNS.
3. Keep the archive, its manifest and the Fastmail account itself.

## Rehearse with synthetic mail

Run the checks end to end on mail you make up, before the move and against
the trial server:

```console
msg() { mkdir -p "$1/cur" "$1/new" "$1/tmp"; printf 'Message-ID: <%s@synthetic.test>\r\nSubject: synthetic\r\n\r\n%s\r\n' "$2" "$2" > "$1/cur/$2:2,S"; }
msg ~/rehearsal/archive/INBOX inbox-1
msg ~/rehearsal/archive/Work work-1
mkdir ~/rehearsal/empty
cargo xtask mail manifest ~/rehearsal/archive --out ~/rehearsal/archive.json
cargo xtask mail reconcile ~/rehearsal/archive ~/rehearsal/empty --inventory inventory.json --copy-missing ~/rehearsal/staged
```

With an inventory that moves `Work` and keeps `INBOX`, the last command copies
`work-1` to `~/rehearsal/staged/<mailbox>/<folder>`. Upload it to a trial
mailbox, snapshot that mailbox, and reconcile the snapshot with
`~/rehearsal/archive.json` as in [step 4](#4-copy-the-reviewed-mail-and-verify-it):
it passes only if the server kept every byte.

## Troubleshooting

- **`changed` messages after an upload:** the server rewrote them, such as by
  adding a header. Compare a pair, then decide with the owner whether the
  change is acceptable before going on.
- **`<directory> is a Maildir folder`:** the snapshot's root holds the inbox
  itself. Set mbsync's `Inbox` to `<directory>/INBOX`.
- **Folders named like `.Work.Contracts`:** the snapshot used Maildir++
  naming. Snapshot again with `SubFolders Verbatim`.
- **`--copy-missing` refuses a manifest:** copying needs the messages' files.
  Pass the snapshot's directory as the source.
