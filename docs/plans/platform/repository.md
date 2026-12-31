# The repository, CI and deployment

This page covers how this repository is reorganized for the platform, how its
databases and piqueld applications are split, and how CI and testing change.

See [the plan's overview](README.md) for what each status means.

## Layout

**Decided.** The application and database crate renames have landed on
`main`. The shared UI package remains **proposed**.

```text
apps/auth          # was auth-service
apps/sourceorigin  # was web: the platform's control-plane API and workers
apps/origin-host   # the hosted Origin data-plane node, built on `origin-server`
apps/web           # the SvelteKit frontend app
crates/database    # shared connection code, separate auth and platform modules
packages/ui        # the shared component library
packages/sourceorigin  # TypeScript SDK for the platform API
```

- **One platform application.** Projects, repositories, private review
  progress, the inbox and integrations are modules of `apps/sourceorigin`
  with background workers. Keep Rust domain types there until another
  consumer needs a shared crate. A separate Rust platform SDK can wait.
- **Origin stays its own repository.** It has a different license: Apache-2.0,
  against PolyForm Noncommercial here. Keeping it apart also keeps SourceOrigin
  an honest consumer of Origin's API.
- **Where integrations live** follows
  [the integrations rule](platform.md#integrations).
- **Telemetry** covers the whole repository, not one service. That is from the
  notes, and `sourceorigin-telemetry` already works that way: see
  [the analytics database](#the-analytics-database).
- **The executable keeps its name.** `apps/auth-service` becomes
  `apps/auth`, and the executable and the operator CLI stay `auth-service`,
  the name the documentation and the deployments use. piquel confirmed it.
- **The database crate is named `sourceorigin-database`,** after its folder.
  piquel confirmed it.

## Databases

**Decided.** Origin Auth and the platform each own a PostgreSQL database,
role and migration history. Share connection, transaction and error
handling in `sourceorigin-database`. Keep SQLx private to the crate and
expose typed operations through separate auth and platform modules.
`apps/sourceorigin` owns the catalog schema and migrations. Coordinate
[name reservations](platform.md#creating-a-project) over the private API.
`apps/origin-host` uses the [private catalog API](origin.md#catalog-access)
over a piqueld link for lookup and atomic updates of hosted `HEAD`.
It needs no platform database credentials. Protect
[every commit](recovery.md#hosted-storage) independently.

### The analytics database

Origin Auth gained a second database in December 2026, after the rest of this
page was written. This is how it is built today:

- **One ClickHouse in each environment,** beside PostgreSQL: the `clickhouse`
  service, with a volume named `analytics`.
- **It holds analytics and telemetry.** An analytics row is called a signal.
  Each signal has its own table and its own retention, 390 days for events.
  Spans are kept 14 days and logs 30. There are no metrics: a chart is a
  query over signals.
- **A signal is declared once,** with `signal!` in `sourceorigin-telemetry`,
  and the declaration is also the table. The `migrate` job creates the
  tables.
- **Three users:** an owner for `migrate`, a writer that only inserts, and a
  reader with limits on every query, which the admin dashboard uses.
- **A service runs without it.** Recording a row never waits and never
  fails. A deployment does need it, since `migrate` fails without it.

**Decided** for the platform:

- **It is never the source of truth.** Product data is in Origin, and the
  platform's own state is in PostgreSQL. No service reads ClickHouse to
  decide anything. It only feeds charts and traces.
- **The platform's services record the same way,** through
  `sourceorigin-telemetry`, into the same ClickHouse. Each service gets a
  writer of its own, so a leaked password is revoked for one service.
- **Signals never name a repository's content,** such as a path, a
  description or a diff. Origin Auth's signals already leave out which
  account a row concerns.
- **No separate analytics application for now.** `sourceorigin-telemetry`
  already abstracts the write backend in-process, so services write straight to
  ClickHouse and keep the three-application topology. ClickHouse read and
  filtering queries stay behind one clean Rust module/crate served by
  `apps/auth` today (and `apps/sourceorigin` once the unified admin dashboard
  moves), never queried directly by SvelteKit. Lifting that crate and
  ClickHouse out into a standalone `apps/analytics` service for external or
  browser callers is deferred to [distant plans](later.md#also-far-away).

**Decided** (10 December 2026) for the Origin node's telemetry: because
`apps/origin-host` imports `origin-server` (which emits standard `tracing`
spans) and initializes `sourceorigin-telemetry`, its internal spans (push,
fetch, diff, verify, landing) and logs flow straight into ClickHouse with no
OpenTelemetry collector. Stock `origin serve` logs structured JSON to stdout.

## piqueld applications

**Decided.** Three applications:

| Application | What it runs |
| --- | --- |
| `sourceorigin-auth` | Origin Auth and its database |
| `sourceorigin-origin` | The Origin nodes, their volumes and the authority key |
| `sourceorigin` | The platform's API, workers and web UI, and their database |

Deploying auth should never restart a node that holds an authority key, which
is why the nodes have an application of their own.

The notes, and this plan at first, also had `sourceorigin-observability`. It
went away: traces, logs and analytics are in a ClickHouse in each
environment, and the Grafana stack is removed. That merged in December 2026.

**Decided:** ClickHouse runs in `sourceorigin-auth`. Its
tables are created by Origin Auth's `migrate` job, and the admin dashboard is
what reads it. The other two applications import it over a private link and
only insert. They keep running when it is down.

**Decided:** the split waits for milestone 1, when `sourceorigin-origin`
actually exists to be deployed. The three repository rename pull requests
merged on 10 December 2026, and the split draft pull request
([sourceorigin#953](https://github.com/sourceorigin-dev/sourceorigin/pull/953))
is held until then. Today one application named `sourceorigin` runs
everything. piquel said on 10 December 2026 that the database holds nothing
worth keeping and may be dropped when the split happens, so nothing moves:
`sourceorigin-auth` is deployed fresh, with a new database, and the old
application is deleted.

## CI by area

**Decided.** Split CI by area of the code, not by language. That is from the
notes.

Today's CI groups jobs by language and kind (`checks`, `web`, `rust`,
`rust-lint`, `e2e`, `docker`, `infra`, `docs`), and a `changes` job decides
from the changed paths which ones a pull request needs.

- The paths each group of jobs reads are now declared in
  `.github/filters.yml`, which CI and `just check-changed` both read. A CI
  overhaul around the engineering standard did that in November 2026. Areas
  are added there; nothing has to be restructured first.
- Declare checks by area: Origin Auth, the platform, the frontend, the SDKs,
  the documentation and the deployment files. Almost everything is Origin
  Auth today, so this waits for the platform's first service. Tracked in
  sourceorigin#776.
- That is the shape of Origin's `checks.toml`, where a check declares its
  inputs, and a result carries over to a new revision when those inputs didn't
  change. Moving to `origin-ci` is then mechanical.
- Generate the Rust part of each area's inputs from `cargo metadata`, and list
  the rest by hand: shared recipes, embedded assets, migrations, Dockerfiles,
  JavaScript packages and deployment files. `cargo metadata` knows none of
  those, and a missing input means a result carried over when it shouldn't
  be. Start with broad inputs and narrow them only with a reason.

Where CI runs is in [CI](origin.md#ci): by hand at first, after review.

## Deployment

**Decided.** Start the piqueld adapters before the first repository moves.
Keep Git and GitHub working alongside Origin and SourceOrigin.

- **Repository contents** ([PQD-180](https://linear.app/sourceorigin/issue/PQD-180)).
  Resolve a branch or target to an immutable Git commit or Origin acceptance.
  Read the manifest and build its services from that same revision when
  they share a source. Record the revision in the deployment. Origin's
  snapshot export (origin#64) supplies the build directory.
- **Repository events** ([PQD-181](https://linear.app/sourceorigin/issue/PQD-181)).
  GitHub push notifications and Origin landing notifications both tell
  piqueld to check the configured source again. An agent pushing a draft
  leaves staging alone. The Origin webhook plugin is origin#24.

piqueld builds directly from an Origin acceptance and records the
[deploy](origin.md#deploys) as a statement. Keep the git mirror available
for repairs. Environments stay in piqueld. The `main` target builds staging,
and production is promoted from staging.

**Proposed first test.** Advance the branch between reading the manifest
and starting the build. The build must use the recorded commit. Repeat
with a target and two acceptances when Origin export is available.

## Tests to add

**Decided.**

- Unit-test domain rules. Exercise the Axum router with real PostgreSQL,
  including concurrent name claims, retries after a lost confirmation
  and changes to the default repository's audience. Keep a few end-to-end
  tests against Origin Auth, including a token for the wrong API audience.
- After publication, run provisioning against the released Origin library.
  Race two attempts to finish the same creation.
- Exercise the shared protocol against both `origin serve` and
  `apps/origin-host`. Interrupt creation between catalog and disk writes,
  then retry and check there is just one genesis.
- Run the integration tests with each new Origin release before upgrading.
- Run the [recovery drill](recovery.md#cutover-tests). Race two conditional
  updates of the same hosted tip. Lose the response to a successful
  [group commit](recovery.md#adaptive-group-commit) and retry each request
  after another publication. Confirm every original receipt survives
  and no operation runs twice.
- Fail a queue retry after evidence publication. Verify the evidence still
  has a successful receipt and queue processing resumes on restart.
- Compare idle long polls with polls containing only hidden writes.
  Both must wait to the deadline and return empty pages with fresh
  [cursors](origin.md#events-and-cursors) of the same size. Reject an
  altered cursor or one used with another repository, caller or filter.
- Split one transaction's events across pages. Rebuild SQLite between
  reads and resume without skipping an event. Interrupt processing before
  saving the cursor and verify redelivery causes no duplicate work.
- Change access during a long poll. Check that the response respects
  current permissions and the consumer reconciles visible state. Repeat
  reconciliation after cursor expiry.
- Let a cursor expire while one check completes and another stays pending.
  Verify that the worker finds current work without needing the original
  notifications. Publish a new request during reconciliation and check
  that it reaches the worker. Confirm the retained result is still
  available to authorized history readers.
- Try a [private submission](triage.md#security-triage) on a host that
  only offers public triage. Verify refusal before upload. On a supporting
  host, interrupt and retry admission. Check that the staged content and
  resulting private change never appear in public listings, counts or
  notifications.
- Issue a [shareable link](triage.md#report-links) on a `ChangeId` and
  record a review decision and a check on revision A. Add divergent
  revisions B and C with different inputs. Query through the SDK and API
  after sync and index rebuild. The change still has one link with its
  original statement ID. Neither new head inherits A's evidence just
  because it belongs to the change. Check that the same link remains
  after the heads converge. Verify that the decision travels
  with the repository and the review conversation stays in SourceOrigin.
- Require [product approval on the change](origin.md#landing-requirements)
  alongside code review and CI. Reject an approval on another change,
  one on the revision alone and one from an unauthorized issuer. Keep
  the valid change approval across a rewrite that invalidates both code
  review and CI. Verify that even matching review and CI statements on
  the change cannot replace evidence covering the new implementation.
- Queue a landing with all requirements met. Withdraw the sole product
  approval before publication and verify that the retry cannot land.
  Supply a replacement and land. Check that the signed acceptance cites
  the replacement, review and CI statement IDs and excludes the withdrawn
  ID. Withdraw the replacement after publication and verify that replay
  preserves the same acceptance and evidence.
- Require both a maintainer approval and passing CI. Alice approves and
  Bob requests changes. Verify that missing CI keeps the landing waiting.
  With passing CI, the same reviews allow landing unless an explicit
  [block rule](origin.md#landing-requirements) covers Bob's objection.
  With that rule in force, withdrawing the objection clears the block.
- Configure a block rule for change-scoped security holds. Publish a
  matching hold before a queued landing retries.
  Check that it blocks the retry and a new revision with fresh review
  and CI evidence. An unrelated change can land without security approval.
  Withdraw the hold and verify that the original change can now land.
- Require a `ci.test` pass from one issuer. Publish independent `PASS`
  and `FAIL` statements from that issuer on the same revision before
  attempting to land. Test both arrival orders with the pass dated
  earlier, later and at the same time as the failure. Both IDs must
  remain active and landing must stay blocked across an index rebuild.
  Verify that a different check on that revision and the same check on
  another revision still count. Before retrying, withdraw the failure
  by ID in one case and explicitly replace it with a pass in another.
  Both retries can land. Withdrawing only the pass leaves a failure
  and still blocks landing.
- Have one issuer add three [independent report links](origin.md#independent-statements)
  of the same kind on one change. Reject attempts by another issuer to
  replace or withdraw the middle link. As the original issuer, replace
  it by ID through the SDK, then withdraw its replacement by ID through
  the CLI. Check after each operation that the other two IDs remain
  active. Rebuild the index and verify that history preserves the
  original IDs, authorship and supersession chain.
- File a report without a patch, then privately link two fixes to it.
  Verify that only authorized readers see the links and that revoking
  access hides them. Disclose both fixes and inspect a public clone,
  statement history, events, notifications and platform responses
  for any trace of the relationship. Publish an advisory and verify that
  its new public statements link the fixes without revealing the report,
  private links or discussion.
- Race a private change's first publication with reads by a caller who
  can read every path but is outside the audience. Verify that neither
  the change nor its events appear. Invite and remove a reviewer, rebuild
  SQLite and verify the current audience and unchanged revision IDs.
  Check that an invitation alone grants no file access or review rights
  and that a narrower credential still limits a member's actions.
- Exercise [audience management and disclosure](origin.md#managing-an-audience-and-disclosing-a-change)
  independently. With only audience management, add and remove a participant
  and verify that public disclosure fails. With only disclosure authority,
  verify the reverse. For each action, test both scopes on the caller's
  own change and another visible change. Only the broader scope should
  allow acting on someone else's change.
- Remove ordinary access while retaining the broader grants and
  `history.full`. Historical inspection still works. Adding participants,
  removing them and making the change public must all fail. Repeat for
  the creator holding the narrower grants and `history.full`. Verify that
  restricted files, redactions and private dependencies stay protected.
- Share two private changes with a [repository group](origin.md#group-audiences).
  Land one on a compatible target and abandon the other. Add a member
  whose last poll preceded the group edit. Verify that reconciliation
  finds both histories while a change no longer shared with the group,
  restricted files and redacted content stay hidden.
- Remove the member during a long poll. With no other grant, verify that
  the response reveals no private events and that reconciliation removes
  the changes from the visible list. Repeat with a direct audience entry
  and then with a second listed group. In each case, keep access until
  the last qualifying entry is gone.
- Try to publish a stack that would expose a private dependency to a
  wider audience.
  Verify rejection and check that promotion, exports and notifications
  disclose neither the dependency nor its contents to unauthorized callers.
- Try to land a private change on public `main`. Verify rejection without
  advancing the target or disclosing the change. Try [whole-change
  disclosure](origin.md#landing-for-a-wider-audience) without authority,
  then with a dependency the wider audience cannot read. Both attempts
  must fail. After authorized
  disclosure with readable dependencies, check that the original change
  and its earlier revisions and reviews are visible under current permissions.
- Separately, create an independent public change from a private result.
  Verify that private approvals and checks cannot satisfy its requirements.
  Land it with its own evidence. Verify that a public clone, history and
  acceptance reveal no private references. Only authorized readers should be
  able to trace the result back to its source.
- Create B1 from A3 with a [derivation link](origin.md#derivation-links).
  Publish A4, delete SQLite and rebuild. Verify that both directions
  still identify A3 and B1. Revoke access to A and confirm that B remains
  readable without any hint of A in links, counts or events. Repeat with
  access to B revoked instead.
- Explicitly include the link when publishing B1 to an authority that
  knows A3. Interrupt publication and check that B1 and the link commit
  together or neither commits. Verify that an unauthorized caller or an
  unknown source cannot establish the link. Publish B1 independently to
  another remote and check that it receives neither the link nor A3's ID.
- Publish a private change and review. An administrator outside the
  audience must need an explicit [full-history grant](origin.md#full-repository-history)
  to inspect that activity. Grant it later and verify the earlier review
  and actors appear in history. Restricted files and diff hunks stay
  hidden. Sync, events and replication rights stay unchanged. Revoke
  the grant between pages and verify the next request loses that access.
- Rebuild the index and check that a queued landing still identifies
  its initiator, executor and triggering approval. Verify redactions
  and retention still apply to full-history readers.
- Rebuild the [browsing and discovery index](platform.md#data-lives-in-origin)
  from scratch. Interrupt a consumer before notification and verify it
  resumes on restart or reconciles current visible state if necessary.
- Tests that `kill -9` the node during pushes and landings.

## Agent tooling

**Decided** as part of milestone 1. The skills agents use today assume git and
GitHub: filing a pull request, watching it, and commenting on it. They need
equivalents for the Origin workflow before the first repository moves.

The engineering standard uses Git to list files and compare the working
copy with a base. [standard#245](https://github.com/sourceorigin-dev/standard/issues/245)
separates those operations so Git and Origin can share the rules and job
selection. SourceOrigin's own documentation checks also use `git ls-files`.
Exercise the tools through [T3 Code agents](roadmap.md#agent-workflow-rehearsal).
