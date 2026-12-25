# The platform

This page describes SourceOrigin itself: what it stores, the services it runs,
how it hosts repositories, and the product ideas discussed so far.

See [the plan's overview](README.md) for what each status means.

## What the platform is

**Decided.** SourceOrigin helps a person manage work happening in parallel.
Whether colleagues or agents made the changes, a reviewer should be able
to tell what happened, what changed since their last visit and which
decisions need their attention.

- **Hosting.** The hosted node uses the same server library as stock Origin.
  People sign in through Origin Auth to contribute. The biggest priorities
  are performance and data safety.
- **Integrations.** The more traditional service: a web UI, a notification
  system, and integrations with outside tools. They listen to Origin's events
  and process them.

## Data lives in Origin

**Decided.** Store portable development records alongside the code in
Origin so outside services can query them.

- Origin stores review decisions and evidence as portable statements.
  An approval can count toward landing. SourceOrigin owns the conversation
  about that approval, other discussions and moderation.
- CI results, deploys and releases use statements on Origin records.
- SourceOrigin owns [vulnerability reports](triage.md#security-triage).
  Issue an Origin statement for a [shareable link](triage.md#report-links)
  and keep confidential relationships solely in SourceOrigin.
- Portable repository metadata belongs in Origin. Keep hosting settings,
  such as the repository's address and suspension state, in SourceOrigin.
  Derive public read access from Origin's policy.
- SourceOrigin can discard the entire repository browsing and discovery
  index and rebuild it from Origin. Given the same catalog and access rights,
  a rebuild must find the same repositories, changes and history.
- SourceOrigin's PostgreSQL database holds the
  [authoritative transaction hash](recovery.md#hosted-storage) for each
  hosted repository. It also holds the project registry, integration
  credentials, notification rules, private review progress, delivery
  state and rebuildable caches.

### The first catalog

**Decided in outline.** Start with two tables. Both have a stable UUID
and creation and update times.

| Table | What a row holds |
| --- | --- |
| Projects | Globally unique slug, display name, optional description, owning Origin Account ID, visibility, creation state, name reservation ID and an optional default repository in this project |
| Repositories | Project ID, slug unique in that project, first administrator for provisioning, hosting state and, once provisioned, the pinned [policy genesis ID](origin.md#a-repositorys-identity) and current private `HEAD` |

Use the catalog ID for references from integrations, notifications and
review progress. A rename or transfer changes neither that ID nor the
[Origin identity](origin.md#a-repositorys-identity). Start with account
ownership. Add organization ownership when organizations arrive.

### Project visibility

**Decided.** Public projects are discoverable. Unlisted projects can be
read by anyone with the URL but stay out of public discovery. Private
projects are visible only to authorized readers. Filter the repository
list, counts and activity by each reader's access under Origin policy.

Everyone who can see the project must be able to read its default
repository. Both public and unlisted projects need an anonymously
readable default. For a private project compare the actual audiences.
Two private resources can have different readers. Other repositories
can be more restricted. A project can exist without a default.

Check this rule when choosing a default, widening project access or
narrowing access to the default repository. Reject an incompatible
settings change and offer to change or clear the default first. Never
open a repository automatically.

**Decided.** A policy change can land directly through Origin. If the
default loses the required audience, immediately stop serving its content,
including cached pages and assets. Show the catalog overview, clear the
incompatible default and notify maintainers to select an eligible
replacement. If access cannot be verified, withhold the content until
it can be checked.

## Permissions

**Decided.** [Origin enforces repository access](origin.md#authorization).
SourceOrigin builds no second permission system. Its permissions page
edits `policy.toml` and lands the change on the `policy` target, where it
is ordered, reviewed and audited like code. Manage a [private change's
audience](origin.md#private-changes) through Origin's change operations.
Keep individual audience lists out of the repository policy.

Include the [group audience warning](origin.md#group-audiences) in the
documentation and dashboard. Show it when sharing a private change with
a group and before adding members to a group. Explain that new members
can see earlier private activity still shared with the group, including
landed and abandoned changes.

Include the [full-history warning](origin.md#full-repository-history)
in the permissions and private-change documentation. Show it in the
dashboard before an owner grants full history and when a contributor
chooses a private audience. Make clear that a future grant can expose
earlier private activity and reviews to someone outside that audience.

## Services

**Decided** (10 December 2026) on the control-plane / data-plane split:

- **Control plane (`apps/sourceorigin`):** one Rust service on axum, sqlx and
  utoipa for projects, reviewed marks, notifications, integrations and
  settings. Every API is described with OpenAPI.
- **Data plane (`apps/origin-host`):** a Rust binary built on Origin's
  `origin-server` library crate, deployed in `sourceorigin-origin` beside the
  authority key and repository volume. It serves repositories, files, trees,
  history and streamed diffs directly, plugging in the
  [hosted catalog](origin.md#catalog-access) (`RepoCatalog`),
  `auth-sdk` (`Authenticator`) and `sourceorigin-telemetry` (`tracing` spans to
  ClickHouse).
- **Web UI (`apps/web`):** SvelteKit rendering pages on a server for search
  engines.
- **No three-hop diff streaming:** on a change page, SvelteKit SSR fetches
  lightweight metadata from `apps/sourceorigin` plus the file tree and first
  few files directly from `apps/origin-host` over the private link; the browser
  streams the remaining file diffs directly from `apps/origin-host` into
  Pierre's `CodeView` worker pool. `apps/sourceorigin` never sits in the middle
  buffering diffs.
- **Private listeners:** internal calls between `apps/origin-host`,
  `apps/sourceorigin`, `apps/web` and Origin Auth use private listeners linked
  through piqueld. See [between services](origin.md#between-services).
- **The platform writes to Origin as the user.** A review only counts if its
  issuer is the caller, so the platform's own credential can't issue one.
  Implement [token exchange](https://github.com/sourceorigin-dev/sourceorigin/issues/70)
  alongside the platform foundation. Direct CLI pushes can still proceed
  independently.

### Public APIs

**Decided.** Every action on the site is available programmatically.
The website, T3 Code, agents and independent clients use the same public
contracts. Each service describes its own API in OpenAPI.

| Service | Operations |
| --- | --- |
| Origin Auth | Sign in, manage identities and delegate access |
| Origin | Read files, changes, dependencies, statements and evidence, submit a review, request a landing and follow events |
| SourceOrigin | Manage projects, repository hosting, discussions, moderation, reports, private viewing progress, the development inbox and integration settings |

The hosted node serves the stock Origin protocol directly. A change page
reads the change from Origin and the caller's viewing progress from
SourceOrigin. The platform API adds no second endpoint for the change.
Use token exchange when a platform operation needs to act on a repository
for the caller.

**Decided.** Serve the platform API at `api.sourceorigin.dev`
and the stock Origin API at `origin.sourceorigin.dev`. Both can use their
own `/api/v1` routes. See [remote addresses](origin.md#remote-addresses).

Register SourceOrigin and Origin as separate API resources with distinct
audiences and scopes in Origin Auth. Reuse the Rust SDK's `BearerLayer`
and typed extractors to validate a request once and enforce the scopes
each operation needs.

The platform API supports lookup by readable name and by stable catalog
ID. Every catalog resource includes its ID, canonical address and version.
Use cursor pagination, structured errors with stable codes, idempotent
creation and expected versions for settings edits. Generate the OpenAPI
document and TypeScript types from the API contract.

**Decided.** Where a stale view could change the caller's intent, the
request names the expected revision or version. The service that commits
the operation checks it atomically. For example, a landing requested for
revision A must never silently select an agent's later revision B. If the
head moved, report the expected and current revisions. If the change has
diverged, return all current heads. Origin must enforce this through queue
retries too. How to handle a queue-generated rebase remains open.

## Hosting and backups

**Decided.** Use one writable host, two durable object destinations
and the [platform-owned tip](recovery.md#hosted-storage). Protect every
committed database update independently. piqueld stops the node to back
up the volume. Keep those encrypted historical backups and an offline
copy of the authority key. A live volume copy remains deferred (origin#86).

Run the [recovery drill](recovery.md#cutover-tests) before moving
development and alongside piqueld's scheduled drills. Prove recovery of
writes made after the last backup, including unlanded work.

**Decided** for
[the analytics database](repository.md#the-analytics-database):

- Its volume is backed up each night with the application's other volumes.
- Nothing depends on restoring it. The restore drill leaves it out, and a
  restore of PostgreSQL or of the node never waits for it.
- Losing it loses charts and traces. Platform audit history lives in
  PostgreSQL. Origin retains [committed repository activity](recovery.md#recording-activity).

## Notifications

**Decided.** A personal development inbox spans all projects. Put work
that needs a decision first, such as a new review, a change updated since
review, a blocked stack or a failed deployment. Show work agents are doing,
pending checks and queued landings separately. Open an updated change at
[what changed since review](#marking-files-as-reviewed).

Keep the activity history separate. Twenty revisions of one change can
produce twenty events and one outstanding review. When a failing check
recovers, clear the item if nothing else needs attention. Notification
rules decide when to interrupt someone.

**Proposed** division of responsibilities:

- Origin Auth owns how to reach a person: verified email addresses, linked
  accounts, channel preferences and the notification bell.
- The platform owns what is worth telling them: rules over Origin's events.
- The platform then never stores an email address.

From piquel's notes: the system should let people follow their projects and
broadcast to channels, with powerful settings for which changes to follow. It
is built on Origin's events. Email goes through Resend, probably by relying on
Origin Auth's email and notification system.

## Integrations

**Decided.** One rule says where an integration lives:

- If a worker needs only Origin's API, it is an Origin plugin, in the Origin
  repository. The git mirror, webhooks, Linear and Discord are examples.
- If it needs accounts, tenancy or billing, it lives in this repository.

piquel would rather keep bespoke, less common plugins in repositories of their
own. That works already, since `origin <name>` runs any `origin-<name>` on
`PATH`. The details are for a later discussion.

### Linking accounts

**Decided.** Letting people link a Linear or Discord account is realistic, and
it keeps the rule above.

- The plugin stays generic. It asks a small interface for a token, and for the
  outside identity that matches a principal.
- When someone hosts it themselves, a configuration file answers.
- On SourceOrigin, the platform answers.
- A person's own links live in Origin Auth.
- A project's installs, such as a Linear workspace and its bot token, live in
  the platform's database.

### Other CI systems

**Decided.** Any CI system built on git becomes a statement issuer through the
[git mirror](origin.md#the-git-mirror): it runs on the mirrored commit and
posts the result back. piquel's notes list Depot, Buildkite, Hydra and
Blacksmith as candidates.

### T3 Code

**Decided.** piquel develops through agents in T3 Code and will run a fork
until T3 Code supports Origin upstream. Every SourceOrigin operation the
fork uses must also be available to other clients through the public API.
Keep the Origin integration usable against any standard Origin server.
The optional SourceOrigin integration adds projects, private review
progress and the inbox. Keep the same split in SDKs and other tools.

- **Milestone 1.** Reuse `VcsDriver`, `VcsDriverRegistry` and the checkpoint
  interface. Thread creation and rollback still call Git directly. Give them
  a shared workspace interface for Git worktrees and Origin workspaces,
  including cleanup and recreation. Try it in the
  [agent workflow rehearsal](roadmap.md#agent-workflow-rehearsal).
- **Milestone 4.** Add a pull request provider so a thread can link to an
  Origin change and show its state, checks and reviews.
- **Later.** Bring the development inbox into the fork. A reviewer can
  select code, ask the responsible agent to revise it, review other work
  and return to the updated diff when the agent responds.

## Friendly to agents

**Decided** as product goals. Let people see which agent wrote a revision,
who delegated the work and which task the change belongs to. Give agents and
people the same operations to review, reorder, abandon and land a stack.
The [development inbox](#notifications) brings back work that needs attention.

Record [initiator and executor](recovery.md#recording-activity) separately
when known. **Open.** How to distinguish an agent using its operator's
sign-in when only one identity is available.

## Product ideas

### Marking files as reviewed

**Decided.** Incremental review is the first review experience to build.
If an agent changes seven of 80 reviewed files, returning to the stack opens
those seven. Show the other 73 as unchanged, which comments refer to code
that changed and which checks ran again or carried over. Keep the full
diff one click away.

Each mark records the revision and the change to the file the reviewer
actually saw. Compare both the base and result at that path with the
reviewed pair. This catches a changed base after a rebase. Include files
the reviewer has never seen. Authors and bots can use the same workflow.

Marks are private state in PostgreSQL. Approval is an explicit review
statement in Origin. Origin decides what the approval still covers. See
[Origin's review and landing plan](https://github.com/sourceorigin-dev/origin/pull/232).

Pin the revision in the client while the reviewer reads. If an agent
pushes, offer to show the update or continue the current review. Save
marks in batches, naming the repository, change, pinned revision and
paths. Derive each file's base and resulting entries from Origin. A late
mark for A must never mark B as viewed. Keep one position per account,
repository, change and path. No persistent review session is needed.

**Dropped.** The original `review.seen` proposal used automatic replacement,
so marking a second file superseded the first. A direct mark also displaced
marks carried over by promotion. [Independent statements](origin.md#independent-statements)
avoid automatic replacement but still let reviewers flood portable
repository history with private viewing progress. A bot doesn't need to
know which files a person looked at.

### Releases

**Decided.** See [releases](origin.md#releases).

### A public part of a private repository

**Decided.** Path rules cover the closed monorepo with public SDKs in one
repository. See [hidden paths](origin.md#hidden-paths).

### Projects

**Decided** (updated 10 December 2026). The project is the top-level unit of
organization, as in piquel's notes. A project groups the repositories of one
product, and a user or an organization owns it. piquel's own would be
`sourceorigin`, `piqueld` and `dirkengine`.

GitHub has only owners and repositories, so people create an organization for
each project to group its repositories: `sourceorigin-dev` is one.

- **Projects are the top level (`<project>/<repo>`).** Every repository URL is
  strictly two segments: `sourceorigin/sourceorigin`, `sourceorigin/origin`,
  `sourceorigin/infra`. Project pages live at `/<project>`, project settings
  at `/<project>/-/settings`, and repositories at
  `/<project>/<repo>/...`. Fixed two-segment paths avoid both web-route
  collisions and Origin HTTP prefix ambiguity.
- **The project page leads with the project.** Give the introduction and
  documentation pride of place, with releases, announcements, recent
  activity and links to the repositories. The file tree belongs in each
  repository. See [project pages and releases](projects.md).
- **Names share one reservation system.** See [names](#names).
- **Owners are not in the URL.** Transferring a project from a person to an
  organization (or another owner) breaks zero URLs.
- **The project owns** integration settings, notification rules and the
  initial visibility default. **A repository owns** its code and policy.
  Assign people manually in each repository at first.
  [Shared membership](later.md#shared-project-membership) can wait.
- **Origin doesn't learn about projects.** It sees a fixed two-segment
  `{namespace}/{repo}` mapped to a stable repository ID.

An earlier design was **dropped** on 10 December 2026: three-segment
`<owner>/<project>/<repo>` URLs and a background worker overwriting every
repository's `policy.toml` from the default repository.

Origin favours one large repository with hidden folders over satellite
repositories, so most projects should hold one to three repositories.

**Decided** earlier:

- A repository is private when it is created: its policy lets only its owner
  in. The owner can make it public. This arrives with Origin's
  [authorization system](origin.md#authorization). Until then Origin's
  defaults apply, and accounts are by invitation only.
- An account may create up to three repositories. Administrators can change
  the limit.
- Every environment has its own Origin node and key: production, staging and
  each preview start from scratch.
- A public repository can be cloned without an account. SourceOrigin
  applies lower [rate limits](triage.md#hosted-limits) to anonymous callers.
- When an account is deleted, the repositories it alone administers are
  deleted with it, after the same waiting period, unless the owner hands them
  to someone else first. The deletion page lists them.

### Names

**Decided in outline.** Keep one registry of names and look-alikes in Origin Auth.
Allow one profile at `/@piquel` and one project at `/piquel` under the same
reservation. Only the name holder may initially pair them. A reservation
alone creates no project. A profile rename leaves any project in place.
An independent project can claim a free name first. It need not create
an account or organization.

Transferring a project keeps both addresses intact. The new owner
gains no rights over the profile. Require explicit consent from the
profile holder to keep the pairing across owners. Keep the name reserved
while either address is in use, then apply the usual retention period.

**Open.** How to allocate reserved names such as `sourceorigin`.

### Creating a project

**Decided.** Origin Auth owns the name registry. SourceOrigin owns the
project catalog. Use a private reservation API across the two databases.

1. Assign a stable project ID to the creation request. Retries by the
   same owner with the same idempotency key reuse it.
2. Ask Origin Auth to reserve the normalized name for that owner and
   project ID. Apply the same look-alike and pairing rules as for handles.
3. Store the project as `pending` in the platform database with the
   reservation ID. Keep pending projects out of public lookup.
4. Confirm that specific reservation with Origin Auth.
5. Mark the matching pending project `active` and return its canonical
   address.

Reserve, confirm and release are idempotent. Cancel only the matching
unconfirmed reservation on a definitive failure. An abandoned hold expires.
If confirmation times out, reconcile it by reservation and project ID.
Retry confirmation or activate the already confirmed project. A confirmed
claim survives a platform crash. An expired or reassigned reservation can
never activate the old project. Releasing a project hold preserves any
paired profile.

### Organizations

**Decided** in outline, and far away: an organization is an owner that isn't
a person, with a roster its projects pick their members from. See
[distant plans and ideas](later.md#organizations).

The [project catalog and homepage](roadmap.md#project-roadmap) come
earlier. Organizations are in milestone 5.

### Smaller features from the notes

Not discussed:

- A viewer for the diff between any two records.

## Dropped

- **Issues as changes.** The idea was that an issue is a change with no code
  yet, and starting work adds revisions to it. piquel wants issue objects that
  can be created in advance, grouped into epics, and linked with metadata. The
  idea is dropped.
- **A project management system.** Not for now. Issues live in Linear, which
  piquel is moving all development to, and a Linear integration is planned.
  piquel's notes suggest discussions and bug reports might go through deep
  Discord integrations.
- **Production as a target.** See [deploys](origin.md#deploys).
- **Reviewed marks as statements.** See
  [marking files as reviewed](#marking-files-as-reviewed).

## Not discussed yet

These come from piquel's notes and have no decision:

- Content moderation and scanning of hosted repositories.
- How to integrate specific registries (Docker Hub, npm, crates.io) with
  [individual releases](projects.md#individual-releases).
- Notifications over Discord, Slack, SMS or SentDM, and announcements for a
  whole repository.
- Money. The notes suggest paying per repository, notably for private ones.
- How to present discussions, bug reports and other community features outside
  [Security triage](triage.md#security-triage).
- Rendering Markdown. The notes name Enhanced.
