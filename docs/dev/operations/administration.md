# Administration

This page helps you run SourceOrigin's accounts: grant administrators, invite
people, help an owner who lost their passkeys, act on an account that breaks the
rules, message an account, send announcements, respond to alerts, and repair
auth's own state.

Two surfaces run the same code (`AdminService` in
`apps/auth/src/admin`, and `AccountService` in
`apps/auth/src/account` for an account's settings):

- **The admin dashboard**, for administrators, at `admin.sourceorigin.dev`, from the
  tailnet only.
- **The `auth-service` command line**, for operators. It has a command for every
  administrative operation, and needs only the database, so it works while auth
  is down. In an environment, run it with `piquelctl app exec` (see
  [running auth-service commands](deploying.md#running-auth-service-commands)),
  and locally with `just auth …`. [auth-service commands](cli-commands.md) lists
  every command with its options.

![The admin dashboard's overview: sign-in counts, recent events and the newest accounts](../../images/admin/overview.png)

The dashboard's **Analytics** page charts traffic, sign-ins and what the
analytics database stores: see
[analytics](analytics.md#read-it-on-the-admin-dashboard).

## Grant the first administrator

Only the command line grants the first administrator, once the environment is
deployed. In production (for staging, use `--env staging` and its own hosts):

1. Create an invitation, since signing up needs one:

   ```sh
   piquelctl app exec sourceorigin auth --env production -- auth-service --operator alice invite create --reason "First administrator"
   ```

2. Open the link it prints, and sign up with a passkey.
3. Grant the new account administrator rights:

   ```sh
   piquelctl app exec sourceorigin auth --env production -- auth-service --operator alice admin grant <handle> --reason "First administrator"
   ```

4. From a device on the tailnet, open `https://admin.sourceorigin.dev`, and sign in
   with the passkey.

Grant further administrators from the dashboard or the terminal:

- **On the dashboard**, open the account from **Users**, select **Grant
  administrator rights**, and give the reason. **Revoke administrator rights**
  takes its place on an administrator's page. Your own page offers neither.
- **At the terminal**, run `admin grant` or `admin revoke`.

To see who administers Origin Auth, select **Administrators** at the top of
the dashboard's **Users** page, or run `admin list`, which lists them oldest
grant first, or `user search --administrators`.

## Sign in to the admin dashboard

1. Open the dashboard. It sends the browser to auth's `/admin` page.
2. Sign in with a passkey, if the browser isn't signed in to Origin Auth at
   all.
3. Select **Confirm with a passkey**. Auth asks for your passkey every time you
   sign in to the dashboard, then sends the browser back, signed in.

If you signed in to Origin Auth with GitHub or Google, that one passkey prompt
is enough: it also confirms your Origin Auth session, as the page says.

Signing in counts as a confirmation for five minutes. A later change asks for a
passkey again, unless you gave one in the last five minutes: the dashboard
sends you to the same Origin Auth page, which names the change and what it
acts on, then brings you back to the change's form. If a form you already
filled in is refused because the five minutes ran out, the page keeps what
you typed: select **Confirm with a passkey** in its notice, which opens a new
tab, then go back and submit the form again. The dashboard signs
you out after 30 minutes without a request, and 12 hours after you signed in.
It also signs you out when you sign out of auth, or when your administrator
rights are revoked. Your security history lists each sign-in to the dashboard,
and your **Devices** page lists the dashboard under the browser it runs in. See
[how the dashboard signs administrators in](#how-the-dashboard-signs-administrators-in).

## Invite someone

An invitation is a single-use signup link. Signing up needs one in staging and
production. Where signup is open (`AUTH_INVITE_REQUIRED=false`), anyone can sign
up, and an invitation is an easy signup link that Origin Auth sends and tracks.

Origin Auth can mail the link for you:

- **On the dashboard**, open **Invitations** and select **Invite someone**.
  Enter the person's **Email address**, choose how long it's **Valid for**, give
  a **Reason**, and select **Invite**.
- **At the terminal**, run:

  ```sh
  auth-service invite create --email jane@example.com --expires-in 7d --reason "For Jane"
  ```

  The command prints the invitation's ID.

The email's **Create your account** button opens `/register` with the
invitation, and the page says which address the account starts with. The
account starts with that address, already confirmed, as its primary address:
opening the mailed link proves the person reads that inbox, as a confirmation
email would. Nobody else sees a mailed link, not even you.

To pass the link on yourself instead, leave out the address (`--email` at the
terminal). The dashboard and the command then show the link once: send it to
the person. It opens `/register` with the invitation filled in, and a signup
through GitHub or Google asks for it on its own page.

A link lasts seven days unless you choose another time, in hours (`24h`) or
days (`7d`). The **Invitations** page and `invite list` show each invitation's
address, if it was mailed, and whether it is open, redeemed, revoked or
expired. History records creating, mailing, redeeming and revoking each one,
with the address it was mailed to.

### Send an invitation again

If the email went astray, send the same link again, with the same expiry:

- **On the dashboard**, select **Resend** on its row of the **Invitations** page.
- **At the terminal**, run `auth-service invite resend <id> --reason "…"`.

To give the person more time, revoke the invitation and invite them again.

### Revoke an invitation

Revoke an unused invitation with **Revoke** on the **Invitations** page, or
`auth-service invite revoke <id> --reason "…"`, with the ID `invite list` shows.
Its link stops working at once.

### Limits

- Mailing an invitation needs email enabled (`AUTH_SMTP_URL`). Without it, the
  dashboard's form asks for no **Email address**, and the terminal refuses
  `--email` before creating anything. A link to pass on still works.
- An address an account already holds confirmed can't be invited, even when
  that account is disabled: its owner signs in instead, once you enable it.
- If another account confirms the address before the person signs up, the new
  account starts without it.
- Only a mailed invitation can be sent again, and only while email is enabled:
  the dashboard offers **Resend** only then. It can't go to an address an
  account has confirmed since, even a disabled account.
- Where signup is open, a signup that starts at GitHub or Google doesn't carry
  the invitation: the account is created without it, and without its address.

## Find an account

```sh
auth-service user search ali     # by ID, or part of a handle, name or email
auth-service user show alice     # the account's profile, emails, passkeys, sessions, known browsers and consents
```

`user search` lists the closest matches first: the account whose ID, handle or
email is what you typed, then handles starting with it, then display names with a word
starting with it. A handle may keep its `@`.

On the dashboard, type into the search box at the top of any page; **/** or
**Ctrl+K** jumps to it. As you type, it lists the dashboard's pages and
actions, such as **Rotate the signing key**, then the accounts and clients the
query finds. Select one, or press **Enter** to open the highlighted result.
**Every account matching**, at the end, opens the **Users** page with every
match.

Commands name an account by its handle, its ID, or a verified email of an active
account.

Reading an account is recorded as a view, once an hour per administrator or
operator, since it shows personal data. Only the audit shows views, not the
owner.

## Disable or enable an account

```sh
auth-service user disable alice --reason "Spam"
auth-service user enable alice --reason "Appealed by email"
```

Disabling ends the account's sessions and refresh tokens, and it can't sign in
until you enable it. It keeps its verified email addresses, so no other account
can verify one of them meanwhile, and enabling it again always gets them back. On the dashboard, open the account, select **Disable** or
**Enable**, and give a reason. The owner sees it in their security history, so
write what was asked, never the evidence. Nobody can disable the last active
administrator's account.

## Change an account's settings for its owner

When an owner asks for help, or an account breaks the rules, change its settings
with the owner's own operations, never by signing in as them:

```sh
auth-service account alice passkeys list
auth-service account alice notifications preferences  # which emails it receives; only its owner changes them
auth-service account alice name set "Alice B" --reason "Asked by email"
auth-service account alice passkeys revoke <passkey-id> --reason "Phone stolen"
auth-service account alice emails remove <email-id> --reason "Asked by email"
auth-service account alice apps remove <client-id> --reason "Impersonating app"
auth-service account alice picture remove --reason "Impersonates someone"
```

On the dashboard, open the account. One page shows its profile, passkeys,
social sign-in, email addresses, sessions, known browsers and connected apps,
and you change each from its own row:

1. Select the pencil or the bin at the end of the row, or **Make primary**,
   **Unlink** or **Remove access**.
2. Give the reason, and confirm with your passkey if the dashboard asks.

Looking never asks for a passkey; a change asks when you make it. **Security
history** and **Notifications**, above the account's recent events, open its
history and its inbox as the owner sees them.

Every change needs a reason, which the owner sees in their security history.
You can view, change and remove, but never add a way to sign in or an address:
see [what is shared](../architecture/surfaces.md#changing-an-account-on-its-owners-behalf).
The dashboard never changes an administrator's account, while the command line
may: it shows the account, yours included, to read only.

## Recover an account

Recovery is for an owner who lost every passkey. It is the weakest point of a
passkey-only account, so it follows
[support's evidence policy](../security/account-recovery.md#supports-evidence-policy)
every time.

1. Read the account and its history, looking for signs someone else already
   holds it, such as an identity linked or a primary address changed recently:

   ```sh
   auth-service user show alice
   auth-service account alice history
   ```

2. Confirm the request through a second channel that existed before it, as the
   evidence policy describes. Keep the evidence in support's own record.
3. If the account holds administrator rights, revoke them first with
   `auth-service admin revoke alice --reason "…"`. Grant another administrator first if it's
   the last.
4. Start the recovery:

   ```sh
   auth-service user recover alice --reason "Lost every passkey"
   ```

   On the dashboard, open the account, select **Recover**, give the reason, and
   select **Send the recovery link**. Write what was asked, never the evidence:
   the reason shows in the account's history.
5. The command first lists the account's recent recoveries, then asks you to
   confirm. If one is in probation, it refuses: find out who used it, and undo it
   first.
6. Tell the owner to open the link sent to their primary verified address,
   within a day. The command also prints it, for an owner without an address:
   give it only through the channel you confirmed in step 2.

Recovering signs the account out everywhere, and removes its unverified
addresses. The link enrolls one passkey, once. For 15 days after, that passkey
signs in but confirms no change, and any other passkey of the account can undo
the recovery. `admin grant` refuses while the recovery can still be undone:
grant administrator rights again once it settles.

### Recover an account someone else held

For an account that was in someone else's hands, also take away every way in the
owner doesn't vouch for. The evidence policy holds this to a higher bar.

1. List the passkeys the owner still trusts with
   `auth-service account alice passkeys list`.
2. Recover with `--revoke`, keeping those:

   ```sh
   auth-service user recover alice --reason "Phone stolen" --revoke --keep <passkey-id>
   ```

   It revokes every other passkey, unlinks every social identity, withdraws
   every consent, and tells every verified address. It only prints the link, so
   it runs at the terminal only.
3. Remove the addresses the owner doesn't recognize, with
   `auth-service account alice emails remove`, and review the clients the
   account owns.
4. Hand the link over through the confirmed channel.

### Undo a recovery

When a recovery wasn't the owner's, and the owner has no passkey from before it
or the account is disabled:

1. Establish the owner through evidence from before the recovery started.
2. Undo it:

   ```sh
   auth-service user undo-recovery alice --reason "Owner confirmed by phone"
   ```

   On the dashboard, open the account, select **Undo recovery**, which shows
   only while a recovery can be undone, and select
   **Undo the recovery**.

In probation, this removes the recovery's passkey, even the last one, withdraws
every consent, and ends every session and refresh grant. An unused link is
cancelled. An owner who still has an older passkey undoes the recovery
themselves, from the link in the recovery's emails.

## End sessions

```sh
auth-service account alice sessions revoke <session-id> --reason "Phone stolen"  # one of its sessions, as `user show` lists them
auth-service account alice sessions revoke-all --reason "Phone stolen"           # every session of the account
```

Each also ends the refresh tokens of the apps signed in through the session. A
session of another account is not found. On the dashboard, open the account and
select **Revoke** next to a session, or **Revoke all**. The owner receives one
**SourceOrigin support signed your account out** notification, whatever the
number of sessions.

The browsers an account knows, whose sign-ins send its owner no
[new-device alert](../architecture/sessions.md#known-devices), are listed under
**Known browsers** on the account's dashboard page, and with:

```sh
auth-service account alice sessions known
```

## Delete or restore an account

```sh
auth-service user delete alice --reason "Asked by email"
auth-service user restore alice --reason "Changed their mind"
```

Deleting signs the account out and schedules its purge in 30 days, unless it is
restored first; its owner can restore it by signing in with a passkey. On the
dashboard, open the account and select **Delete**, or **Restore**.

> **Warning:** `user delete --immediately` purges the account now, and can't be
> undone. Only the terminal offers it.

See [data export and account deletion](../architecture/account-deletion.md).

## Message an account

A message tells one account's owner something about their account, such as why
it was disabled or what support needs from them. It lands in their inbox (see
[notifications](../architecture/notifications.md)), and is emailed to their
primary verified address whatever their email preferences, since it is about the
account itself. The owner can't reply, so say in the text how to reach support.
A message has no separate reason: its text says why.

> **Warning:** sending a message can't be taken back, and its text never
> changes afterwards.

On the dashboard:

1. Open the account and select **Send a message**.
2. Write the **Subject** and **Text**, then select **Preview the email**.
   Writing and previewing need no passkey.
3. Check the email as it will be sent, as a mail app shows it, with its
   **Plain-text version** below, and the address it goes to. Select **Edit**
   to change the text.
4. Select **Send**, then go back to the account's page. If your passkey
   confirmation ran out while you wrote, the page keeps the message and asks
   you to confirm in a new tab first: do so, then select **Send** again.

From the command line:

```sh
auth-service account alice message --subject "About your account" --body-file message.txt
```

The command reads the text from the file, or from standard input with
`--body-file -`, and asks for confirmation before it sends.

A message goes to an account in any status, so the owner of a disabled account
can learn why. An administrator's account takes one too, from the dashboard as
from the command line: unlike the dashboard's other changes, a message changes
nothing about it. Sending records a `message_sent` event with who sent it, but
not the text, which may be personal: the inbox and the queued email hold the
message's only copies, so purging the account deletes both, as their own
[retention](../architecture/account-deletion.md#what-auth-stores-and-for-how-long)
does in time. The owner's
security history doesn't list the message, since their inbox shows it.

## Send an announcement

An announcement tells accounts what they must know, such as a security incident
or a change to the privacy policy: a subject and a plain text, to every account
or to up to 1,000 chosen ones. Each recipient gets it as a notification in their
inbox (see [notifications](../architecture/notifications.md)), and by email at
their primary verified address if they have one and receive announcements by
email, which they may turn off. An **essential** announcement is emailed to
every recipient with such an address, whatever their preference, and carries no
unsubscribe link: mark one essential only for a security incident, or a change
to the privacy policy or terms. To tell one account something about itself,
[message it](#message-an-account) instead.

On the dashboard:

1. Open **Announcements** and select **New announcement**.
2. Write the **Subject** and **Text**. Choose **Everyone**, or **These
   accounts**: paste a list, one handle, verified email or account ID per line,
   or type into the search box, which lists the accounts it finds as you type,
   then select **Add** beside each account. Finding and adding save nothing.
3. Turn on **Essential** if every recipient must receive it by email.
4. Select **Save draft** to check the email first, or **Send** to send it now.
   Saving a draft needs no passkey; sending asks for one.

> **Warning:** sending can't be taken back, and the text never changes
> afterwards.

From the command line:

```sh
auth-service announcement draft --subject "Security incident on 2 November" \
    --body-file incident.txt --everyone --essential  # or --to alice --to bob; prints the draft's ID
auth-service announcement show <id>               # its text, recipients, and once sent, its emails
auth-service announcement edit <id> --subject "…" --body-file - --to alice  # without --essential, it is not
auth-service announcement send <id> --revision <n>  # the revision `show` printed; asks first
auth-service announcement discard <id>            # a draft only
auth-service announcement list
```

A draft goes to nobody, and any administrator may change or discard it. Its page
shows the email exactly as it will be sent, as a mail app shows it, with its
**Plain-text version** below, whether it is essential, and how many recipients
its email reaches.
Sending sends only the revision that was saved or checked: a draft changed
meanwhile, by another administrator say, is refused, to be checked again. Once
sent, its page says how many recipients read it. One to everyone goes to every
account at that moment, disabled ones and ones being deleted included, since
SourceOrigin still holds their data. Sending records an `announcement_sent` event with
who sent it and to how many accounts. Its emails go out on a delivery channel of
their own, so sending one to every account holds back no verification or
recovery link (see
[announcements](../architecture/delivery-queue.md#announcements)).

## Manage handles

```sh
auth-service handle rename old-name new-name --reason "…"
auth-service handle reserve jane --reason "For Jane, joining in May"
auth-service handle rename someone jane --allow-reserved --reason "Kept for this account"
auth-service handle unreserve jane --reason "Jane joined as @jane-b"
auth-service handle release old-name --reason "Trademark dispute"
```

- **Rename** gives an account a new handle without the 30-day cooldown of the
  settings. It never takes a handle another account holds or held, or one that
  looks like it (see [handles are public](../security/handles.md)). The owner
  sees the reason, and apps receive the new `preferred_username` once they
  refresh the profile.
- **Reserve** keeps a handle and its look-alikes from signup, settings and
  new projects until you unreserve it. An account already holding it keeps
  it. `rename --allow-reserved` gives one account the handle and leaves the
  reservation in place, even for that account's projects. Built-in names
  such as `admin` and `support` stay reserved.
- **Release** frees a handle no account holds anymore, for cases like a
  trademark dispute. To free a current handle, rename its account first. A
  deleted account's handles are freed on their own a year after its purge.
  A name in use by a project stays reserved and cannot be released.

`handle reserved`, `handle released` and `handle check` list the reserved
handles, the released ones with the current handle of the account that held each,
and the accounts whose handle is reserved. The
dashboard's **Handles** page does all of this, and an account's **Change
handle** page renames it.

## Repair outbound deliveries

Messages for other systems, such as back-channel logout tokens and email, wait
in a queue until a worker sends them.

1. List what failed:

   ```sh
   auth-service deliveries list --status failed
   ```

   Each row says what was sent, such as `New sign-in email` or `Back-channel
   logout`, to whom, by handle or by the app's name, and the last error.

2. Fix the cause, such as an app's logout endpoint or the Resend key.
3. Retry each delivery with `auth-service deliveries retry <id> --reason "…"`,
   or give up on one with `auth-service deliveries cancel <id> --reason "…"`.

On the dashboard, the **Deliveries** page lists the newest 100 the same way:
what each sends, to whom, linking the account and the app, then its status, its
attempts and its last error. Choose a status and a channel, then select
**Filter**. A failed or cancelled delivery has a **Retry** icon at the end of
its row, and a pending or failed one a **Cancel delivery** icon. Hold the
pointer over a row's first cell to read the delivery's ID and its stored
destination, such as an app's logout URL.

After 30 days, cleanup deletes a failed or cancelled delivery. See
[the delivery queue](../architecture/delivery-queue.md), and for email,
[mail not going out](incidents.md#mail-not-going-out).

## Check the audit history

```sh
auth-service audit list --user alice --kind session_revoked   # who caused each, and why
auth-service audit list --user alice --views   # with administrators' views of the account
auth-service audit list --id <event> --json    # everything recorded about one event
auth-service audit verify                      # recompute the tamper-evident chain
```

On the dashboard, the **Events** page lists events, one line each: when, what
happened and who caused it, with an administrator or operator marked. Accounts
read by their handle and apps by their name. A deleted app reads by its ID. A purged
account reads "the account", or "an administrator" if one acted. It counts
the matches beside its title, filters by a full account ID or a kind, which it
suggests, as you type, and its **Show views** switch adds the views. Select an event to open its
page, which says the rest: the reason as the administrator or operator wrote
it, the account, client and resource it concerns, each linking its page unless it
is a purged account or a deleted resource, which read by their ID, the
facts of its kind, the device and IP address of its request, its kind and ID, its
trace ID, which opens
[the trace](analytics.md#look-up-a-failed-request), and the event as
Origin Auth stores it. The events on an account's page and on the overview
open the same pages.

With `--json`, `audit list` prints the same. The `administrator`, `user`,
`subject`, `client` and `api` of an event each hold an `id` and a `name`. Once
deleted, a `subject`, `client` or `api` keeps its `id`, and its `name` is `null`.
When the account that acted is purged, `administrator` is left out and `user` is
`null`; `actor` still holds its ID.

An event about a changed app names the settings that changed. One about a
changed API says that it was renamed, or which of its scopes was added,
described anew or removed. On the terminal, `audit list --json` shows the same.
The event never holds the new name or description. For a change recorded before
events said what changed, the event's page reads "not recorded", and `--json`
shows an empty `changed` for an app and no `change` for an API.

The **Audit** page shows the last verification, and **Verify now** runs
another. Auth also verifies the chain on its own once no verification, other
than one with `--key`, has been recorded for six hours, so the page always shows
a recent one; `audit verify` and **Verify now** push the next automatic run
back. A verification that finds the chain broken, other than one with `--key`,
raises an alert (see
[respond to an alert](#respond-to-an-alert)). Below the verification, the page
lists the chain's checkpoints, newest first, each with a button that copies the
command pruning through it. See
[audit history](../security/audit-history.md), which also explains pruning.

## Respond to an alert

An alert tells administrators about a condition that needs their attention,
such as a broken audit chain. It stays current while its condition holds, and
clears on its own once the condition no longer does. If the condition changes,
or clears and comes back, a new alert is raised.

When an alert is raised, every active administrator gets a notification in
their SourceOrigin inbox, emailed to their primary verified address. Its email can't
be turned off. Both link the dashboard's **Alerts** tab, unless auth serves no
dashboard. An alert raises no new notification while it stays current, so
follow it on the dashboard's **Alerts** tab, or with `auth-service alerts list`.

Post updates on an alert to say where its handling stands: **Investigating**,
**Fixing** or **Monitoring**, with a note such as who is on it, its reason. The
first update acknowledges the alert: it stops counting as a warning, though it
stays current while its condition holds.

While any alert has no update yet, the overview shows a banner counting them,
the sidebar marks **Alerts**, the top bar's warning sign counts them, and the
status bar counts each one as a warning. The top bar's bell beside it counts
your own unread notifications, and opens your inbox on auth.

On the dashboard:

1. Open **Alerts**, or select the warning sign in the top bar. Each current alert shows what it says, its ID, when it was
   raised and last seen, and its updates, newest first.
2. Select **Post an update** on the alert, choose its **Status**, and write a
   **Note**, such as who is on it.
3. Select **Post an update** in the dialog to post it.
4. Select **See previous alerts** to read the alerts that cleared, with the
   updates posted on them.

At the terminal:

```sh
auth-service alerts list                 # the current alerts; --previous for those that cleared
auth-service alerts update <id> --status fixing --note "Restoring from backup"
```

A note is personal data, like a change's reason: it is deleted after 90 days,
or sooner if its author's account is purged, and the update itself stays. See
[alerts](../architecture/database.md#alerts) for how they are stored.

Each alert says what to look at. Auth raises these:

| Alert | Raised when | Clears when |
| --- | --- | --- |
| **The audit chain is broken** | a verification, other than one with `--key`, finds the chain broken | such a verification finds it intact |
| **The audit chain's checkpoints stopped** | the sealer refuses to sign a checkpoint over events that no longer match | the sealer signs a checkpoint again |
| **Accounts keep failing to be purged** | accounts whose deletion is due failed to be purged 3 times in a row | no account has |
| **Cleanup is falling behind** | 3 cleanup passes in a row on one replica run out of time | a pass deletes everything due |
| **The audit chain can't be verified** | 3 automatic verifications in a row on one replica fail, finding the chain neither broken nor intact | a verification, other than one with `--key`, is recorded |
| **Cleanup keeps failing** | 3 cleanup passes in a row on one replica fail | a pass works |

## The command line

- Commands need only `AUTH_DATABASE_URL`. Some need more configuration:
  - `invite create` needs `AUTH_PUBLIC_BASE_URL` and `AUTH_TOKEN_DIGEST_KEY`, to
    derive its link, and `AUTH_SMTP_URL` to mail it.
  - `invite resend` needs `AUTH_SMTP_URL`.
  - `user recover` needs `AUTH_PUBLIC_BASE_URL` and `AUTH_TOKEN_DIGEST_KEY`, to
    derive its link.
  - `client origin add` needs `AUTH_PUBLIC_BASE_URL`, to tell auth's own domain
    apart.
  - `keys rotate`, `keys revoke` and `keys rewrap` need
    `AUTH_KEY_ENCRYPTION_KEY`, to seal and open the signing keys.
  - `keys digest-usage` needs `AUTH_TOKEN_DIGEST_KEY`, to name the keys it
    counts.
  - `keys audit` needs `AUTH_PUBLIC_BASE_URL` and `AUTH_AUDIT_KEY_PROVIDER`.
  - `audit verify` and `audit prune` need `AUTH_PUBLIC_BASE_URL`, to pick the
    environment's audit key. `audit prune` connects as the schema owner when
    `AUTH_DATABASE_OWNER_URL` is set, since auth's own role may not delete
    events.
  - `analytics report`, `analytics trace` and `analytics query` need
    `ANALYTICS_READER_URL` and `ANALYTICS_READER_PASSWORD`, to read ClickHouse.
- Commands that change a lot describe the change and ask for confirmation:
  `user disable`, `user delete`, `user recover`, `user undo-recovery`,
  `admin revoke`, `client disable`, `client suspend`,
  `client delete`, `client rotate-secret --grace 0`,
  `client revoke-registration-access`, `resource delete`,
  `keys revoke`, `keys rotate
  --now`, `keys rewrap`, `handle release`, `audit prune`, `announcement send`, and `account …
  message`, `passkeys revoke`,
  `identities unlink` and `sessions revoke-all`. Without a terminal, they
  refuse unless given `--yes`.
- A command prints its result on standard output: a table, an account's or a
  client's details, or a single value, such as `invite create`'s link or a new
  client secret, alone on its line so a script can capture it. Everything else
  goes to standard error: what a change did, as `Info:`, something surprising,
  as `Warning:`, the question before a change, and a failure, as `Error:` with
  each of its causes. Times are in UTC, and colour is used only on a terminal,
  unless `NO_COLOR` is set or `TERM` is `dumb`.
- `--json` prints the result as JSON for scripts, and each message, question
  and failure as one JSON object per line on standard error, such as
  `{"info":{"message":"Disabled alice and ended its sessions."}}`. The
  service's log lines, such as `INFO event recorded`, share standard error, so
  read only the lines that start with `{`. A usage error is clap's own text.
  A result has the shape of the view the dashboard shows, as defined in
  `sourceorigin_common::admin`: `user search` (`UserPage`), `user show`
  (`UserDetail`), `audit list` (`EventPage`), `client list`, `client show`
  (`ClientDetail`: a listed client with its kind, dates, secrets and whether it
  has a registration access token),
  `invite list`, `admin list`, `announcement list`, `announcement show`
  (`AnnouncementDetail`), `audit verify`'s result, and `alerts list`
  (`AlertDetail`, from `sourceorigin_common::alerts`). A single value is an
  object with one key, such as `{"link":"…"}`.
- Each change, and each view of an account, is recorded as an event with its
  operator: `--operator`, else `AUTH_OPERATOR`, else `$USER`, and the host name.
  Without any of them, as inside `piquelctl app exec`, which sets no `$USER`,
  administrative commands refuse to run, so nothing is recorded as an unknown
  operator's.
- Failures print their causes and exit with 1. Usage errors exit with 2.

## How the dashboard signs administrators in

Auth serves the dashboard on its admin listener (`AUTH_ADMIN_LISTENER`, port
8081 in every environment), for the dashboard's own origin
(`AUTH_ADMIN_ORIGIN`). Only the private `admin` route reaches that port, while
auth's health check stays on 8080. The dashboard's pages call `AdminService`
in-process: there is no admin API.

The dashboard is no OIDC client, so it needs no client or secret: an
administrator signs in by a passkey handoff from auth's `/admin` page, as
[signing in to the admin dashboard](#sign-in-to-the-admin-dashboard) shows.
Administrators can't grant or revoke their own rights, and nobody can revoke the
last administrator's. The dashboard never changes an administrator's account:
revoke their rights first. Every change is recorded as an event with its
administrator.

See [admin.sourceorigin.dev](../architecture/surfaces.md#adminsourceorigindev) for the
handoff, the dashboard's session and its confirmations.
