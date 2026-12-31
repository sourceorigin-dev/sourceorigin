# Adding an administrative operation

This guide adds an operation administrators run, such as reserving a handle, on
every surface: the `auth-service` CLI and the admin dashboard, through one
`AdminService` method. The examples follow `ReserveHandle`, which reserves a
handle for a reason.

The operation's own logic lives once, in `AdminService`. The CLI and the
dashboard are thin adapters that say which `Operator` acts, so the operation
checks its operator itself and both surfaces run the same rules.

## What you'll have at the end

- An `AdminOperation` variant, which the CLI and the dashboard must both handle:
  a match and a test fail until they do.
- An `AdminService` method that authorizes its operator and records what it
  changed as a domain event, in the audit history.
- A CLI command, which a test checks runs the operation.
- A dashboard page, or a reason, in its variant's doc comment, why only the CLI
  runs it.
- The owner told, when the operation changes their account.

## Before you start

- Decide whether the operation reads or changes. A read records nothing, unless
  it shows an account's personal data, which records a view. A change records
  an event, with the reason every change takes. The owner of an account it
  changes sees that reason in their history, as for disabling an account.
- If the operation changes a setting the owner also changes, it is an account
  setting instead: follow [adding an account setting](account-setting.md).
- New tables or columns come first: [adding a migration](migration.md).

## 1. Name the operation

Add a variant, with its doc comment, to `AdminOperation` in
`apps/auth/src/admin/operation.rs`:

```rust
/// Reserve a handle, so nobody takes it until an administrator gives it.
ReserveHandle,
```

The next steps fill in what this breaks:

- the build, until the dashboard maps the operation in `AdminApplication::page`;
- the tests' build, until `AdminOperation::invocation` names it;
- the test `every_operation_has_its_command`, until a CLI command runs it.

## 2. Write the service method

Add the method to `AdminService`, in the module of its area under
`apps/auth/src/admin/service/`, such as `accounts.rs`. It takes the
`Operator` first, and checks it itself:

- **A read** gets the database from `self.database.read(operator)`, which first
  checks that the operator may read, and returns views from
  `sourceorigin_common::admin`, which the dashboard renders and the CLI prints
  as JSON: `Self::views` converts stored records into them. A read of an
  account's personal data records a view with `operator.record_view`, as
  `view_user` does. A read of the analytics takes the `AdminAnalytics` and gets
  ClickHouse from `analytics.read(&self.database, operator)`.
- **A change** takes the operator's `Reason` and runs in one transaction. On an
  account, it locks the account with `operator.lock(&mut tx, user_id)` first,
  which refuses another administrator's account unless the CLI acts. It ends
  with `Self::finish(tx, operator, &reason, subject, events)`, which checks the
  operator again after the last write, records the events with the reason and
  commits.

```rust
pub(crate) async fn reserve_handle(
    &self,
    operator: &Operator,
    handle: Handle,
    reason: Reason,
) -> Result<(), AdminError> {
    if handle.ensure_unreserved().is_err() {
        return Err(AdminError::HandleReserved);
    }
    let mut tx = self.database.begin().await?;
    if !tx.handles().reserve(&handle, reason.as_str()).await? {
        return Err(AdminError::HandleReserved);
    }
    let reserved = DomainEvent::Handle(HandleEvent::Reserved { handle });
    Self::finish(tx, operator, &reason, None, vec![reserved]).await
}
```

Every change takes a `Reason`, which is stored with each of its events as
personal data, and which the owner of an account it changes sees in their
history. `operator.context(&reason)` is the only way to attribute a change's
events, so none is recorded without one: use it for an event the change records
before `finish`, such as through another service. A read records with
`operator.reading()`, which has no reason. A change whose own content says why,
such as an announcement's text, records `Reason::see_message()` instead of
asking for one.

A refusal is an `AdminError` variant in `apps/auth/src/admin/error.rs`:
its message says what to fix, its `reason()` names it, and its arm in
`From<AdminError> for ApiError` sets its status.

## 3. Record its event

Add the event to its group in `DomainEvent`, in `crates/common/src/events/mod.rs`:
`HandleEvent` for a handle, `ClientEvent` for a client. Give it the name it is
stored under in its `#[serde(rename = "…")]`. That name never changes, and
`DomainEvent::kind` returns it. An event that fits no group gets a group of its
own, declared beside the others. The event holds only typed IDs, enums and
timestamps; anything that identifies a person is `Personal<T>`. The
compiler then asks for its arms:

- its group's `columns`: the client and the session it concerns, the IDs
  stored in columns of their own;
- `DomainEvent::history_entry` (`crates/common/src/events/history.rs`): whether
  the owner sees it in their security history. An entry also needs its
  `HistoryEntry` variant and its text in `crates/ui/src/settings/timeline.rs`;
- `DomainEvent::notification`: whether the owner is told. See
  [adding a notification](notification.md);
- the dashboard's words for it, in `EventRow::describe`
  (`crates/ui/src/admin/events.rs`): its summary, which the event feeds show
  and its page is titled, and its facts, which its page lists. Add a moment
  with `.at(..)`, so it reads as a date, and mark with `.at_a_glance()` the one
  fact a feed shows, if one tells the event from others of its kind. Start from
  `Description::worrying` or `Description::routine`: its dot in the feeds then
  says "Worth a look" or "Routine". What an administrator or operator did is
  always worth a look.

Events join the [tamper-evident audit history](../security/audit-history.md)
with no change of yours. Before changing an event that already shipped, read
[domain events](../architecture/database.md#domain-events): older releases must
still read what a newer one writes.

## 4. Add the CLI command

Add a variant to the command enum of its area in `apps/auth/src/cli/`,
such as `HandleCommand` in `handle.rs`. Its doc comments are what `--help`
prints, and the [command reference](../operations/cli-commands.md):

```rust
/// Reserve a handle: signup and the settings refuse it and its look-alikes until
/// an administrator gives it with `rename --allow-reserved`, or `unreserve`s it.
Reserve {
    /// The handle.
    #[arg(value_parser = Handle::parse)]
    handle: Handle,
    /// Who or what it is kept for: 1 to 500 characters.
    #[arg(long)]
    reason: Reason,
},
```

Then:

1. Run it in the enum's `run`, through the `Console`'s `service` and `operator`.
   An account is named by `UserRef` and resolved with `console.user`.
2. Name its operation in `Administration::operation`, in
   `apps/auth/src/cli/mod.rs`:
   `HandleCommand::Reserve { .. } => Op::ReserveHandle`.
3. If it cuts off access, as disabling an account does, flatten a `Confirm` into
   it: the command then asks on a terminal, and needs `--yes` without one.

A new group of commands is a variant of `Administration`, with its arm in
`Administration::dispatch`.

## 5. Add the dashboard page

Add the page to the module of its tab in `apps/auth/src/web/admin/`, such
as `handles.rs`. A change's page shows its form on `GET` and makes the change on
`POST`. In outline:

```rust
/// `/handles/reserve`: reserves a handle, saying who or what it is kept for.
#[route([GET, POST] "/handles/reserve")]
pub(super) async fn reserve(
    cx: &Cx,
    form: Option<Form<Administered<Reservation>>>,
) -> Result<Response> {
    let admin = App::confirmed(cx).await?;
    let service = &App::of(cx).service;
    let back = href!(check).resolve(cx);
    let refused = App::submit(cx, form, back.clone(), |input| async move {
        // Parse the form, then call the service as `admin.operator`.
    })
    .await?;
    // Render `sourceorigin_ui::dashboard_change(change: Change::ReserveHandle, ...)`.
}
```

- `App::confirmed` finds the administrator and requires the dashboard's own
  recent passkey confirmation, or sends the browser to sign in or confirm, and
  back.
- Most change forms are an `Administered<C>`: the form's own fields, `C`, and
  the `reason` every change posts. The reason defaults to empty, so a form
  posted without one decodes, and `Reason::parse` refuses it on the page as it
  refuses a blank one. `C`'s fields are flattened, so each must decode from
  text: strings, IDs, `Checkbox` and text enums do, but numbers, and `Option`s
  that read an empty value as `None`, don't. A form with one declares its own
  `#[serde(default)] reason` instead, as the administrator grant's
  `GrantForm` does. So do `CreateInvitation`
  (`apps/auth/src/web/admin/invitations.rs`), `ApproveOrigin`
  (`apps/auth/src/web/admin/origins.rs`) and `OperatorDraft`
  (`crates/ui/src/admin/clients.rs`), and the alert update's `UpdateForm`
  posts its reason as `note`.
- `App::submit` makes the change, goes back to `back` once it is made, and
  otherwise returns the refusal, which the form shows with what was typed.
  `App::submit_reason` parses the reason first, then hands the change and its
  `Reason` on. A change whose form posts only its reason takes a `ReasonForm`,
  an `Administered<()>`, and `App::reason_change` serves its whole page.

A page that lists or shows an account, app or API holds its `AccountRef`,
`ClientRef` or `ApiRef`, and renders it with ui's `name_link`: people read a name,
linked to its page, never a bare ID. The service's view brings it from the
[query](../architecture/database.md).

Declare the form beside the page, as `Reservation` is, when the page's own
markup writes its fields. A form that a `sourceorigin-ui` component renders,
such as `DraftAnnouncement`, is declared in ui beside that component, and the
page converts it into the service's input. `sourceorigin_common::admin` holds
views and the searches the service takes, never forms: a page's query is
declared in ui too, as `UserSearch` is.

The page's words are a `Change`, one row of the `changes!` table in
`crates/ui/src/admin/mod.rs`. A row starts with a `///` comment saying what the
change does, then gives, in this order, its `title`, `description`, `button`,
`label`, the `reason` it asks for and `danger`. It sets a `label` only when the
button opening the page says something other than its form's button
(`label: title` when it says the page's title), and `danger: true` only when
the change takes something away. Link the page from the list it belongs to, as
the handles page links its changes with an `Action`.

`AdminApplication::search_action`, beside it, decides whether the top bar's search
finds the operation, and the compiler asks for each new one. A change that acts
on no account or client, such as reserving a handle, has one page: make it a
`SearchAction` in `crates/ui/src/admin/mod.rs`, with its name and the other words
people search for it by, and search links it by its route. Any other
operation returns `None`.

Map the operation to its page in `AdminApplication::page`
(`apps/auth/src/web/admin/mod.rs`): `Op::ReserveHandle => &handles::reserve`.
The router mounts every page it maps, under the paths of
`routes::dashboard::PREFIXES`; a page under a new top-level path adds it there.

An operation that only the CLI may run maps to `None`, and its variant's doc
comment in `AdminOperation` says why, as `PurgeUser` and `PruneAuditChain` do:

```rust
/// Delete the audit history through a checkpoint. Only the CLI runs it:
/// pruning needs the schema owner, which auth never holds, so the
/// dashboard's audit page shows the command instead.
PruneAuditChain,
```

## 6. Tell the owner

If the operation changes an account, its event's
`DomainEvent::notification` arm decides whether the owner is told, in their
inbox and by email. Support's changes usually tell them: see
[adding a notification](notification.md).

## Test it

1. Test the service method in `apps/auth/src/admin/tests/`, in the file
   of its area: what it changes, the event it records, and what it refuses.
2. Give the operation a command line in `AdminOperation::invocation`
   (`apps/auth/src/cli/tests.rs`).
   `every_operation_has_its_command` parses it and checks that it names the
   operation.
3. Test the dashboard page in `apps/auth/src/web/admin/tests/`, and in
   a browser in `tests/browser/admin.spec.ts`, if it does more than the pages
   tested already.

```console
just test -p auth-service
just db test -E 'test(admin)'
```

## Document it

1. Run `just docs reference`, which adds the command to the
   [command reference](../operations/cli-commands.md).
2. Show the task in [administration](../operations/administration.md), on the
   CLI and on the dashboard, or say why the dashboard can't do it.
3. If the operation changes what administrators may do to an account, update
   [auth, account and admin surfaces](../architecture/surfaces.md).
4. If the owner sees it, in their history or their inbox, say so in the user
   guide.

The CLI is the most complete surface: the
[surfaces rule](https://github.com/sourceorigin-dev/sourceorigin/blob/main/AGENTS.md#surfaces)
lets an operation stay CLI-only only with its documented reason.
