# Roadmap

This page orders the work. It starts from what GitHub does for piquel's
projects today, because the plan is to replace each of those things, and ends
with the milestones.

See [the plan's overview](README.md) for what each status means.

## What gates leaving GitHub

The web UI is not what gates the move. Things that only speak git do:

| What GitHub or git provides today | What replaces it | Milestone |
| --- | --- | --- |
| A remote to push to | A hosted Origin node behind Origin Auth | 1 |
| Pull requests and review | Changes and `review` statements, from the CLI first, then the web UI | 1, then 3 |
| The merge queue | Origin's landing queue | 2 |
| GitHub Actions | Checks run by hand after review, then an `origin-ci` worker in a sandbox | 2, then later |
| Deploys: piqueld builds from a git URL on a webhook | piqueld builds from an Origin acceptance, told by a webhook | 2 |
| Cargo git dependencies and Nix flakes | The one-way git mirror | 1 |
| Agent workspaces and pull requests in T3 Code | An Origin workspace adapter and agent skills, then a pull request provider | 1, then 4 |
| Notifications | The platform's notification system | 4 |
| Issues | Linear, which piquel is moving all development to. A Linear integration is planned | Not this plan's |

## Where things stand on 23 December 2026

Publish Origin before adding it to any downstream project. The platform
API, name reservations and embeddable server have landed. The catalog
and Origin Host wait for the release. GitHub stays authoritative until
the recovery and agent drills pass and the Git mirror can supply a repair build.

```mermaid
flowchart TD
    B["Merged · Origin server library and HTTPS"] --> F["Phase 0 · Finish the merge stack"]
    F --> J["Phases 1–4 · Local publication, replay and private sync"]
    J --> V["Phase 5 · Test packages, review the draft and publish Origin"]
    A["Merged · Platform API and reserved names"] --> C["Project and repository catalog"]
    V --> C
    V --> H["Phase 6 · Origin Host"]
    C --> H
    H --> D["Clone, push, land and fetch on a disposable host"]
    D --> R["Lose the primary and recover acknowledged work"]
    P["Two object copies, protected PostgreSQL HEAD and piqueld restore"] --> R
    V --> W["Standard and T3 Code workspaces"]
    W --> T["Run two agents without Git"]
    V --> E["piqueld snapshot export adapter"]
    R --> M["Milestone 1 · Origin hosts its own source"]
    I["CLI device sign-in, server OIDC and health checks"] --> M
    T --> M
    G["Prove the Git mirror and repair path"] --> M
    M --> L["Milestone 2 · Deploy accepted snapshots with piqueld"]
    E --> L
```

### Progress by project

- **Origin.** Six of the seven December efforts landed. The server now
  accepts a host catalog and authenticator ([#239](https://github.com/sourceorigin-dev/origin/pull/239)).
  HTTPS (#236), nested ignores (#237), checkout fixes (#242, #246, #249)
  and forward verification (#238) landed. The [history format](origin.md#before-keeping-history)
  landed across #240, #241 and #250. The [merge stack](https://github.com/sourceorigin-dev/origin/pull/244)
  is open and rebased. Its [revision extension](https://github.com/sourceorigin-dev/origin/pull/265)
  now preserves the timestamp. See [revision compatibility](#revision-compatibility).
- **SourceOrigin.** [#963](https://github.com/sourceorigin-dev/sourceorigin/pull/963)
  added the platform schema, authenticated account lookup, OpenAPI and
  TypeScript types. The catalog tables and `apps/origin-host` still need building.
  The [deployment split](https://github.com/sourceorigin-dev/sourceorigin/pull/953)
  remains open.
- **Origin Auth.** Project name reservation, confirmation and release
  (#964, #982) and delegated token exchange (#965, #983, #984) landed.
  Native redirects and dynamic registration also landed (#978, #979).
  Origin's current `login` uses an existing token. Device sign-in in the CLI
  and OpenID Connect validation in the stock server remain open.
- **Standard.** [#246](https://github.com/sourceorigin-dev/standard/pull/246)
  lets callers supply changed paths. It landed after the 0.2.0 release.
  [#247](https://github.com/sourceorigin-dev/standard/pull/247) is open.
  Its filesystem walk misses tracked files that now match ignore rules.
- **T3 Code fork.** The workspace adapter and evaluation cases are local
  work. The initial probe exercised creation, listing, stacking, draft
  preservation and removal. Repeat the [full rehearsal](#agent-workflow-rehearsal)
  with the current Origin CLI.
- **piqueld.** #1094, #1095 and #1097–1099 separated checkout and webhook
  handling from Git and GitHub, and pinned builds to the selected revision.
  Building an Origin acceptance ([PQD-180](https://linear.app/sourceorigin/issue/PQD-180))
  and deploying on landing ([PQD-181](https://linear.app/sourceorigin/issue/PQD-181))
  remain in review and in progress respectively. Only the Git and GitHub
  adapters have landed. Backup repositories
  ([#723](https://github.com/sourceorigin-dev/piqueld/pull/723)) are in progress.
  Scheduled backups, restore and restore drills remain open (PQD-80, PQD-85, PQD-88).

### Work that can start now

Review the [merge stack](#revision-compatibility). The following work
already has pull requests. Keep its APIs independent of the store layout.

- [Origin #278](https://github.com/sourceorigin-dev/origin/pull/278)
  guards layout upgrades. Use that guard for future exclusive migrations.
- [Origin #279](https://github.com/sourceorigin-dev/origin/pull/279)
  reads workspace state. Test discovery and navigation without moving
  repository `HEAD`. [Origin #280](https://github.com/sourceorigin-dev/origin/pull/280)
  exports an exact signed acceptance without copying private transactions.
- [Origin #277](https://github.com/sourceorigin-dev/origin/pull/277)
  covers names and metadata. [Origin #276](https://github.com/sourceorigin-dev/origin/pull/276)
  prepares releases. [Standard #249](https://github.com/sourceorigin-dev/standard/pull/249)
  and [#250](https://github.com/sourceorigin-dev/standard/pull/250)
  cover shared versioning and release notes. Merging tooling publishes nothing.

### Release and cutover boundaries

**Coordination.** The SourceOrigin design thread manages each phase,
checks its results and coordinates the next handoff. Keep the
[existing pull requests](#work-that-can-start-now) with their owners.
[Adaptive group commit](recovery.md#adaptive-group-commit),
[publication boundaries](recovery.md#publication-boundaries),
[landing publication](recovery.md#publishing-a-landing),
[full-history access](origin.md#full-repository-history),
[private event cursors](origin.md#events-and-cursors),
[offline recovery for consumers](origin.md#consumer-progress),
[retention obligations](recovery.md#what-each-instance-must-retain),
[local edits and offline undo](recovery.md#local-edits-and-active-workspaces),
[historical file selection for redaction](origin.md#erasing-content)
and [offline pins](recovery.md#offline-pins) are settled.
The [cursor lifetime](origin.md#cursor-lifetime) defaults to 30 days
per token and is configurable per host. Engineering still needs to
choose the retention encoding, CLI syntax and event ID encoding.

| Phase | Work | What to verify |
| --- | --- | --- |
| 0 | Finish the [merge stack](#revision-compatibility) and record performance baselines | Read and write both canonical revision forms. Keep the same datasets for later measurements. |
| 1 | Define canonical transactions with [activity facts](recovery.md#recording-activity) and [`ends_publication: bool`](recovery.md#publication-boundaries), [acceptance IDs](#acceptance-compatibility) and atomic compare-and-swap of filesystem `HEAD` | Pin vectors for singleton and grouped publications. Only a group’s final transaction may become `HEAD`. After a crash, readers see either the old or the new committed state. |
| 2 | [Rebuild SQLite](recovery.md#rebuilding-the-store) and separate workspace histories | Publish a draft and review, reject another upload, delete SQLite and reopen. Only the published records return. Navigation leaves `HEAD` unchanged. Repack and repeat. |
| 3 | Make [publication](recovery.md#publishing-a-change) atomic across the CLI, SDK and server | Interrupt multipart pushes. Run the [landing and group commit tests](recovery.md#publication-tests). Check ordered validation, atomic visibility and per-operation receipts. A failed queue retry leaves the evidence receipt intact. |
| 4 | Protect [sync and history](recovery.md#sync-and-local-work). Replace numeric positions with [opaque cursors](origin.md#events-and-cursors) across the server, SDK, CLI, OpenAPI and CI worker | Test retrospective full-history grants and revocation separately from file access. Verify resumption within a transaction, hidden-only polls and reconciliation after expiry or access changes. |
| 5 | Freeze, test and [publish Origin 0.1.0](#distributing-origin-to-the-other-projects) | Keep the supported fixture, test interrupted upgrades and packaged consumers, then review the release draft. |
| 6 | Connect the hosted adapters and run the [loss drill](recovery.md#cutover-tests) | Recover through the protected tip, extend both signed chains, pass the agent rehearsal and prove the Git repair path before switching authority. |

**Phase 1 checks.** Exercise shallow history, deferred snapshots and
withheld subtrees. Verify that each exception applies only within its
scope. Expire two attachment references together and confirm that the
statements survive. Keep any bytes still required by another statement,
revision description or workspace. Simulate a failed write to either
destination and verify that hosted `HEAD` cannot advance.

**Phase 2 checks.** Delete SQLite and reconstruct the same obligations
from committed history and independent workspace roots. Use two workspaces
with different path permissions. Verify that cached bytes in one cannot
grant access in the other. Fetch and evict an unpinned historical snapshot
without moving `HEAD`, then repeat with explicit offline retention and
verify that eviction preserves required content. Remove a required object
and confirm that verification reports damage and blocks writes.

**Phase 2 [redaction checks](origin.md#erasing-content).**

1. Put two files in a tree. Reference one of them outside the tree too.
   Apply default redaction. Verify that listing, internal names, traversal
   and direct retrieval of the exclusive file by ID are blocked. Only a
   reader authorized for the outside reference can still read the shared
   file.
2. Repeat from the original state with explicit recursion. Verify that
   the preview identifies the outside reference and that committing the
   redaction blocks both files everywhere in the repository.
3. Restore an older backup and rebuild SQLite with a stale cache. Repeat
   after committing a lift. Verify that both decisions survive replay and
   neither file becomes readable.
4. Separately redact just the shared object, leaving both paths intact.
   Lift the redaction and confirm that neither historical path serves it.
   Deliberately reintroduce the identical object and verify that both
   paths serve it again across eligible revisions. Repeat with revoked
   access, an overlapping redaction or an expired reference and verify
   that each restriction still holds.
5. Rename a file with content A, edit it to B, then delete it and reuse
   the path for C. Keep a copy of A elsewhere. Select the original file's
   history and verify that the preview lists A and B once each, shows the
   authorized shared reference and excludes C unless explicitly included.
6. Move lines into a different file and include an ambiguous rename.
   Verify that the preview suggests the destination for inspection without
   selecting it and requires a choice for the rename. Cancel and verify
   nothing was published. Repeat and publish exactly the IDs confirmed
   by the administrator.

**Phase 2 offline edit check.** In a partial clone, restore a file from
an older version held only in cache. Record the edit without writing a
new blob or downloading unrelated files. Remove the editing workspace
so it cannot mask a missing revision requirement. Disconnect, clear the
cache, delete SQLite and rebuild. Verify the revision and its local
dependencies, inspect the diff and recover both file versions offline.
Keep a second workspace active on unrelated paths throughout. Verify
that its materialized files and needed bases remain available offline.

**Phase 2 offline undo check.** Switch from A to B to C in one workspace
and from X to Y in another. Give each checkout distinct files and bases.
Disconnect, clear the disposable cache, delete SQLite and rebuild offline.
Verify C and Y. Confirm that remote bytes unique to A are eligible for
eviction unless a local edit, pin or another workspace still requires them.
Undo once in each workspace. Recover B and X with their materialized
files and bases intact. Repository `HEAD` must stay unchanged. Check that
undo cannot expose restricted or redacted content.

**Phase 2 [offline pin checks](recovery.md#offline-pins).**

1. Pin a target. Pin a change whose only head is A. Pin an older acceptance
   and an older revision separately. Use distinct files so fixed pins cannot
   mask a lost snapshot. Advance the target and create concurrent revisions
   B and C from A. After B finishes downloading, interrupt the downloads
   of C and the new target snapshot. Clear
   the cache and rebuild SQLite offline. The previous target snapshot
   and A must still be usable.
2. Retry and verify the new target snapshot and both B and C offline.
   Pin B separately, then converge the change at D. Verify the change pin
   follows D and every fixed pin still serves its original readable
   snapshot. Leave the working copy and local edits untouched throughout.
3. Land one pinned change and abandon another. Remove the workspace and
   simulate disk pressure. Verify that all pins survive. Unpin one and
   check that no bytes are deleted by that action. Evict eligible content
   separately and confirm that shared bytes required by other roots remain.

**Phase 3 push checks.** Exercise both [local retention policies](recovery.md#local-retention-after-a-push).
Push revision A, lose its reply and create revision B locally while the
outcome is uncertain. Keep both revisions required until reconciliation.
Recover A's committed receipt after the remote advances again. By default,
keep A until explicitly released. With storage saving enabled, only A's
local obligation may be released. Keep B and all objects still required by
B, another workspace or a pin. Verify that release alone deletes nothing.
Repeat the [phase 2 rebuild](recovery.md#rebuilding-the-store) before and
after reconciliation and check the same obligations. A staged upload that
never commits must release nothing under either policy.

**Phase 4 [cursor clock checks](origin.md#cursor-lifetime).** Use a
controlled clock.

1. Issue A on day 0 and B on an empty successful poll on day 29.
   Verify A resumes just before day 30 and expires at day 30. B still
   resumes at its own position until it expires at day 59. Repeat with
   a nonempty page. On a second host configured for one hour, check
   expiry just before and at the hour without changing the first host.
2. Compare an idle repository with ones receiving heavy visible or
   hidden activity. Restart the server and rebuild SQLite between polls.
   Verify identical expiry times and exact resumption for valid cursors,
   including partway through a transaction.
3. Revoke access before expiry and verify a valid cursor grants no
   access to newly restricted events. On expiry or an access change,
   [reconcile currently visible work](origin.md#consumer-progress) and
   verify that a new request arriving during reconciliation is handled.

**Phase 4 pin refresh check.** Exercise fetch, pull and an active event
subscription separately without a background daemon. Each must refresh
affected pins automatically when Origin learns of an update. Verify
that hidden heads stay hidden and that revoked access and redactions
apply even during an interrupted refresh.

Settle the local format before 0.1.0. A migration cannot infer publication
times, queue authority or results never recorded. Origin assumes durable
tip updates. Proving [hosted PostgreSQL durability](recovery.md#hosted-storage)
is a phase 6 requirement. Its design and implementation are deferred.

### Distributing Origin to the other projects

**Decided.** Origin and SourceOrigin are separate projects. Origin's full
name is `origin-src`, its domain is `origin-src.dev` and the executable is
`origin`. Use Origin in prose. Release the Rust workspace together from
one tested commit. Hold downstream dependencies until the crates are
published. Do not use interim Git or local path dependencies across projects.

**Package names.** Set `homepage` to `https://origin-src.dev` on every
published Origin crate. Keep `origin-src` as the CLI package so
`cargo install origin-src` installs `origin`. The CI plugin already uses
its library. Rename `origin-core` to `origin-repo` for repository storage,
policy and landing, and `origin-platform` to `origin-os` for filesystem
and process operations. Keep `origin-shared`, `origin-client`,
`origin-server` and `origin-ci`. Include `origin-merge` from the merge
stack and extract `origin-workspace` for local tools. Discover publishable
packages from Cargo metadata and recheck availability before publication.
The names
[origin-core](https://crates.io/crates/origin-core),
[origin-platform](https://crates.io/crates/origin-platform) and
[origin-cli](https://crates.io/crates/origin-cli) are already in use.

**Release flow.** Extract reusable workspace version management and AI
release notes from piqueld into Standard. Use the published helpers in
Origin. Follow
[piqueld's release process](https://github.com/sourceorigin-dev/piqueld/blob/main/docs/dev/releasing.md)
with a final review of the actual GitHub draft before publishing any crate.

1. Run `just release 0.1.0`. Reuse the workspace version if it already
   matches. For later bumps, open or resume a version PR.
2. On the chosen commit, test the packaged crates in an isolated consumer,
   run compatibility checks and build the CLI archives and checksums.
3. Create a draft GitHub Release with those files and AI highlights above
   the full changelog. For the first release, summarize shipped features
   and limitations. Later releases start at the last published release tag.
   Always retain explicit breaking changes and upgrade instructions, even
   if generation fails. Preserve the maintainer's edits on retries.
4. After the maintainer reviews the draft, a single publish action verifies
   the commit, version and artifacts, publishes crates in dependency order
   and then publishes the reviewed GitHub release. On partial failure, keep
   the draft and resume only after matching any published packages to the
   candidate. Never replace a published version.

### Statement subject compatibility

**Origin format and API planning.** At `c182ca0f`, Origin's
[event subjects](https://github.com/sourceorigin-dev/origin/blob/c182ca0f/crates/origin-shared/src/event.rs#L81-L88)
can identify a change. Both [statements](https://github.com/sourceorigin-dev/origin/blob/c182ca0f/crates/origin-shared/src/object/statement.rs#L21-L23)
and [statement queries](https://github.com/sourceorigin-dev/origin/blob/c182ca0f/crates/origin-shared/src/api.rs#L261-L265)
still require a record ID. Account for the new [change subject](origin.md#statements-about-a-change)
when reviewing the portable format for the 0.1.0 freeze.

Plan canonical encoding, validation, indexing and sync together with
issuance and lookup through the CLI, SDK, HTTP API and OpenAPI schema.
Add a canonical vector for the new subject and verify that existing
record subjects retain their bytes and IDs. Exercise [change and revision
semantics](repository.md#tests-to-add) through the SDK and API.
[Independent statements](origin.md#independent-statements) reuse existing
supersession links. The exact subject encoding and any migration of
existing kinds such as abandonment remain open.

### Acceptance compatibility

**Before the 0.1.0 freeze.** In Origin `c182ca0f`, the canonical
`Acceptance` record contains the body and signature. Hashing the
[unsigned acceptance](recovery.md#publishing-a-landing) changes the
prototype acceptance IDs, including [policy genesis](origin.md#a-repositorys-identity).
Regenerate the candidate history and pins together. Never silently replace
a saved identity on mismatch. The change propagates through predecessor
and policy references, promotions, revision bases and statements that
name an acceptance. Records whose encoded bytes stay identical keep
their IDs.

Keep the existing PR owners. Check these interactions on the integrated
candidate before publishing.

- **Merge stack (#265–266).** Preserve both revision forms. Refresh
  affected fixtures and pin vectors for unsigned acceptance bytes, IDs,
  detached signatures and the enclosing private transaction separately.
- **Layout guard (#278) and workspaces (#279).** Refresh the supported
  store fixture before freezing it. Exercise full and shallow clone pins,
  catalog identity checks and read-only workspace base resolution.
- **SDK and export (#280).** Carry the detached signature alongside the
  acceptance in authorized transfers. Update pack readers, CLI, SDK and
  OpenAPI together. Verify the signature and target membership. Export
  the exact pinned tree after a later landing and reject a signed loser.
  No client needs the authority's transaction to verify the acceptance.
- **Packaging (#277 and #276).** Run the [publication tests](recovery.md#publication-tests)
  and exercise the final fixtures with the packaged consumers. Keep the
  released fixtures immutable from 0.1.0 onward.

### Revision compatibility

**Finding on 23 December.** [Origin #265](https://github.com/sourceorigin-dev/origin/pull/265)
at `7635941b` reads an optional edit recipe directly after the author.
Origin's `main` at `c182ca0f` writes an eight-byte timestamp there.
The PR's decoder rejects the checked-in revision fixture as an unknown
recipe tag (`08`). **Resolved on the branch.** The rebased PR at
`69039a00` reports the original eight vectors unchanged, two new recipe
vectors and a passing mixed-history test. It still awaits merge.

**Merge order on 23 December.** Start with #244, then #255 and #257
through #264. The encoding change in #265 precedes the first writer in
[#266](https://github.com/sourceorigin-dev/origin/pull/266). Finish the
stack through [#275](https://github.com/sourceorigin-dev/origin/pull/275)
before preparing 0.1.0.

**Deferred.** The [ORI-103](https://linear.app/sourceorigin/issue/ORI-103)
stack provides Origin's first API for language-aware merges. Keep its
scope unchanged. Origin should understand programming languages in
greater depth, especially to merge everyday code changes more reliably.
Decide the scope and design in a later discussion.

**Decided before 0.1.0.** Rebase the stack onto the timestamped format.
Keep every byte through the timestamp unchanged. End snapshot-only
revisions there. Append a version tag and recipe only for revisions with
operations. Lock down both cases with canonical vectors, check rejection
of unknown tags and test clone, push, fetch, landing and restore with
both kinds. Ship readers for both forms in the first release. Never strip
a recipe to serve an old reader because doing so changes the revision ID.
Keep the store layout, record encoding and software versions separate.

**Compatibility from 0.1.0 onward.** Every later client must be able to
read earlier history, including output from 0.1.0. A newer client may
migrate an older store layout. Migrations must resume after interruption
and preserve canonical bytes, IDs and detached signatures. Keep 0.1.0
fixtures in release checks.

Reserve format changes for minor releases (`0.x.0`). Patch releases
preserve compatibility. An old client that encounters a recognized newer
format it cannot read must stop and tell the user to update Origin.
Distinguish that case from damaged data. Defer protocol negotiation.

### After publication

- **SourceOrigin.** Build the [catalog](platform.md#the-first-catalog).
  Reserve a name, save the pending project, confirm the reservation and
  activate it. Expose repository lookup and provisioning over a private
  piqueld link. Retry after an interrupted creation. Embed the server in
  `apps/origin-host`, verify genesis, reuse open stores by ID and test a
  second checkout after a restart. Split [CI by area](repository.md#ci-by-area).
- **Standard.** Use the published workspace API for tracked and new
  non-ignored files, changed paths relative to a base and per-file
  recoverability. Queries must leave drafts untouched. The T3 Code fork
  can use the released CLI.
- **piqueld.** Use the published client to export the snapshot of one
  exact acceptance. Verify that advancing the target mid-build leaves
  the selected files unchanged.

## Where things stood on 12 December 2026

Origin's `main` now includes clone, push, fetch and remote landing, plus the
first permissions work through origin#140. Clones can start at the tips
(origin#224). That matters for [recovery](platform.md#hosting-and-backups).
The next experiment is the [agent workflow rehearsal](#agent-workflow-rehearsal).

### Work proposed on 12 December

**Decided.** Start three implementation efforts in parallel while GitHub
remains authoritative.

1. Build the [platform API](platform.md#public-apis) and its
   [database foundation](repository.md#databases).
2. Extend Origin Auth's [name reservations](platform.md#creating-a-project)
   to projects and expose the private reservation API.
3. Implement Origin Auth [token exchange and delegation](https://github.com/sourceorigin-dev/sourceorigin/issues/70)
   for services acting on a user's behalf.

The [project and repository catalog](platform.md#the-first-catalog)
depends on the first two. Token exchange can ship independently.

**Proposed follow-up and parallel work.**

- **SourceOrigin.** Open a known change in a disposable local repository. Use Origin's API
  directly for revisions, statements, landing requests and waiting reasons.
  Update the result from Origin's events. This exercises the
  API through origin#140. The [Origin review plan](https://github.com/sourceorigin-dev/origin/pull/232)
  identifies later steps for browsing (origin#145), permission checks
  (origin#148) and handovers (origin#149). Hosted writes on behalf of the
  reviewer from the platform service also need Origin Auth's token exchange
  (sourceorigin#70). Add private viewing progress and explicit review
  decisions, then review and land the change in SvelteKit.
- **Development tools.** Start [standard#245](https://github.com/sourceorigin-dev/standard/issues/245)
  and the [T3 Code workspace adapter](platform.md#t3-code). Use completed
  tasks to test the workflow without risking the only copy of new work.
- **piqueld.** Start the [source adapters](repository.md#deployment) with
  the existing Git and GitHub implementations. The first end-to-end Origin
  deployment stays in milestone 2.

## Where things stood on 10 December 2026

### Origin

- `main` has the stack up to origin#124, merged between 23 and 25 November:
  targets, policy and the landing queue, workspaces, the operation log,
  `OriginService`, the HTTP API with its client SDK, `origin serve` and
  `origin repo create`. The engineering standard followed on 26 November.
  Nothing but two dependency updates has merged since.
- The rest of the stack was split into smaller pull requests, and all of it
  is open: origin#125 to origin#137 for clone, push, fetch and remote
  landing, origin#138 to origin#152 for permissions and tokens, and
  origin#153 to origin#164 for CI. The original origin#5, origin#6, origin#16
  and origin#17 sit on top of their parts.
- About 25 pull requests that bring the code to the engineering standard are
  open beside the stack, origin#186 to origin#221.
- origin#39 is fixed and closed. origin#19 is fixed by origin#158, which is
  still open.
- Nothing else in v0.1 has started: origin#76 ignore files and origin#77
  times on records. No v0.2 issue has started.
- So v0.1 is about half merged, and Origin still cannot be hosted: `main`
  serves a repository but has no clone or push, and no permissions.
- **Decided:** the thread that owns the stack hears only about what changes
  the stack. Every other decision is recorded here and in Origin's issues,
  and waits there. The shapes of times on records, a repository's identity
  and the subject encoding are in origin#77, origin#78 and origin#44. None of
  them changes a pull request in the stack, so none was sent.

### SourceOrigin

- Sign-in for Origin is done. Device sign-in (sourceorigin#68), APIs as
  resources (sourceorigin#71), the client credentials grant
  (sourceorigin#69) and the handle lookup (sourceorigin#773) merged on
  29 November.
- sourceorigin#849 merged on 6 December, see
  [the account API](frontend.md#the-account-api).
- The cleanup pull requests that touched every crate have merged, about 330
  commits since this plan was branched. Seven pull requests are open, none
  of them wide. The reorganization, sourceorigin#775, no longer waits for
  anything.
- Not started: the reorganization, token exchange (sourceorigin#70), CI by
  area (sourceorigin#776), the SvelteKit app, and moving the Rust pages from
  Topcoat to maud.
- Origin Auth now writes analytics to ClickHouse, deployed as a service of
  the `sourceorigin` application. See
  [the analytics database](repository.md#the-analytics-database).

### piqueld

- Volumes as daemon objects (PQD-83) are done. Backup repositories (PQD-84)
  and volumes, backups and daemon settings (PQD-89) are in progress. Restore
  drills (PQD-88) have not started.
- Building from an Origin repository (PQD-180) and deploying on a landing
  (PQD-181) are still in triage. Both wait on Origin.

## Where things stood on 13 November 2026

### Origin

- The repository is `sourceorigin-dev/origin`, public, under Apache-2.0.
- `main` has the platform crate, records and on-disk storage, pack files, the
  record index, the change workflow, and statements with promotion.
- Everything a host needs is still an open pull request. They form one linear
  stack, each based on the one before it, all rebased on `main` on 10 November
  and all mergeable. This is the order they merge in:

  | Order | Pull request | What it adds |
  | --- | --- | --- |
  | 1 | origin#13 | Targets, policy and the landing queue |
  | 2 | origin#36 | Deleting objects, and remembering when they were stored |
  | 3 | origin#37 | Dropping statement payloads past their retention |
  | 4 | origin#14 | Copy-on-write workspaces |
  | 5 | origin#15 | The operation log, undo and watch |
  | 6 | origin#4 | `OriginService`, the HTTP API and the client SDK |
  | 7 | origin#5 | Clone, push, fetch and remote landing |
  | 8 | origin#6 | Capabilities and scoped tokens |
  | 9 | origin#16 | The `origin-ci` plugin |
  | 10 | origin#17 | The swarm scenario skill |

- CI is green on all of them except origin#17, whose macOS job fails while origin#16 below
  it passes. Nobody has looked into why.
- So Origin cannot be hosted yet. piquel needs time on Origin before the
  platform work can start properly.
- **Decided:** nothing in the stack has to change for hosting. Everything a
  hosted node needs is additive, so piquel reviews and merges the stack from
  the bottom. See [what was found in the stack](origin.md#what-the-stack-already-has).
- The stack was read for the places this plan depends on, about 30,000 lines
  in all. It was not reviewed for correctness.
- The design document is `docs/design.md` in that repository.
- The thread that owns the stack was asked to fix its two known defects:
  origin#19, where a CI result can stand for a `checks.toml` other than the
  target's, and origin#39, where superseding a statement isn't serialized.

### SourceOrigin

- This repository holds Origin Auth and a small site. About 128,000 lines of
  Rust: `apps/auth-service` 70,000, `crates/database` 20,000, `crates/ui`
  14,000, `crates/common` 12,000, `crates/auth-sdk` 9,000.
- `apps/web` is 500 lines: the homepage and the policies.
- Milestones: v0.1 has 17 open issues, v0.2 has 10, v0.3 has 9, v1.0 has 72.
- The v0.2 issues the platform needs already exist:

  | Issue | What it adds | Why the platform needs it |
  | --- | --- | --- |
  | sourceorigin#68 | Device authorization grant | The `origin` CLI has no other way to sign in |
  | sourceorigin#69 | Client credentials grant | Workers and services sign in as themselves |
  | sourceorigin#71 | APIs as resources with their own scopes | Origin's API is such a resource |

- Later issues that touch the plan: sourceorigin#76 personal access tokens, sourceorigin#89 MCP
  clients and sourceorigin#90 scoped grants for agents, all in v1.0. sourceorigin#90 overlaps with
  Origin's own scoped tokens (`origin token issue --scope ... --ttl ...`).

### piqueld

- piqueld builds services from a git URL and syncs its manifest on a GitHub
  webhook. It is piquel's own project, and it will learn to build from Origin.
- SourceOrigin is the priority. Features of piqueld and of Origin Auth are
  placed where SourceOrigin needs them, whatever milestone they were in.
- The backup features milestone 1 needs are in piqueld's v0.2: piqueld#127
  control-plane backups, piqueld#332 scheduled environment backups with their
  volumes, piqueld#335 volumes as daemon objects, piqueld#336 backup
  repositories, piqueld#337 restoring volumes and environments, piqueld#341
  volumes, backups and daemon settings.
- Restore drills, piqueld#340, were moved from piqueld's v1.0 to its v0.2,
  because milestone 1 ships one.
- btrfs storage pools, piqueld#339, stay in piqueld's v1.0.
- piqueld's issues moved to Linear, in the `PQD` team, after this was written.
  The backup issues there are PQD-80 scheduled backups, PQD-84 backup
  repositories, PQD-85 restore and PQD-88 restore drills. Building from an
  Origin repository is PQD-180, and deploying when Origin reports a landing is
  PQD-181; both wait on Origin.

## Origin's milestones

The original four milestones below record the GitHub issue groupings.
They predate the [publication design](recovery.md). The storage boundary
is now needed with one writer. These groupings do not set package versions.

| Milestone | Epic | Issues |
| --- | --- | --- |
| **v0.1**, the prototype, merged | origin#42 the prototype, merged | The ten pull requests above; origin#19 and origin#39, the known defects; origin#76 ignore files; origin#77 times on records |
| **v0.2**, hostable | origin#43 identity | origin#44 principals are stable IDs; origin#45 OpenID Connect; origin#46 `origin login`; origin#47 display name lookup; origin#48 readable `policy.toml` |
| | origin#49 authorization | origin#50 the authorization design; origin#51 repositories start closed; origin#34 revocable and per-repository tokens |
| | origin#52 operating a server | origin#33 TLS for remotes; origin#53 `origin-server` library crate with `RepoCatalog` and two-segment routes; origin#54 health endpoints; origin#55 telemetry; origin#56 a repository format version; origin#20 pack format errors; origin#57 `origin verify`; origin#78 a repository's identity in its genesis; origin#79 rotating and recovering authority keys; origin#80 redacting a record's content; origin#85 a restored node takes back what it signed |
| | origin#60 agents | origin#61 agent skills for the Origin workflow. origin#21, a typed library API, is its other sub-issue and stays in v0.3 |
| | No epic | origin#58 the one-way mirror to git; origin#59 colocated mode (on hold) |
| **v0.3**, daily use | origin#62 deploys | origin#63 a convention for deploy statements; origin#64 exporting an acceptance's snapshot for a build; origin#24 webhooks |
| | No epic | origin#81 the diff between two records |
| **v1.0**, the rest | origin#65 more than one server | origin#66 the storage boundary; origin#67 coordination without `flock`; origin#68 events that survive a change of server; origin#28 remotes on plain storage |
| | origin#69 policy and paths | origin#71 hidden paths; origin#72 an authority key per repository; origin#87 private changes |
| | No epic | origin#82 importing a git repository; origin#83 storage and request budgets; origin#86 a consistent copy of a live repository; everything else that was open: origin#22, origin#23, origin#25, origin#26, origin#27, origin#29, origin#30, origin#31, origin#32 and origin#35 |

Origin's v0.1 and v0.2 are what milestone 1 below needs, and its v0.3 is what
milestones 2 and 3 need. Agent skills are in v0.2. The T3 Code fork takes
priority over colocated mode. origin#70, a
target that accepts landings only from another target, is closed: see
[deploys](origin.md#deploys). origin#84, creating a repository over a private
admin API, is closed as superseded by origin#53: see
[finding repositories](origin.md#finding-repositories).

## What Origin needs first

The prototype stack, HTTPS, the embeddable server and the
[history prerequisites](origin.md#before-keeping-history) have landed.
Milestone 1 still needs the following work.

1. Server OpenID Connect ([ORI-236](https://linear.app/sourceorigin/issue/ORI-236))
   and CLI device sign-in ([ORI-237](https://linear.app/sourceorigin/issue/ORI-237)).
2. Health endpoints ([ORI-245](https://linear.app/sourceorigin/issue/ORI-245)).
3. [Verification](https://linear.app/sourceorigin/issue/ORI-248) and replay
   after a restore, with piqueld's backups, the protected database tip
   and [independent object storage](recovery.md#hosted-storage).
4. The [Git mirror](https://linear.app/sourceorigin/issue/ORI-249),
   [agent skills](https://linear.app/sourceorigin/issue/ORI-252) and the
   [T3 Code workspace adapter](platform.md#t3-code).

origin#51, repositories that start closed, was on this list. It now comes
with the authorization system, before accounts open to anyone: see
[authorization](origin.md#authorization).

The first repository can be provisioned by the operator. Self-service
creation can wait for the platform API.

To build the platform's service against:

1. origin#47 the display-name lookup (for stock `origin serve` and the CLI).
2. origin#81 diffs (streamed directly from `apps/origin-host` to the browser).
3. origin#24 webhooks, origin#63 deploy statements and origin#64 exporting a
   snapshot.

Not on the path: origin#48 readable policy files, origin#50 the authorization
design with origin#51, origin#34, origin#79 key rotation, origin#55
telemetry, origin#80 redaction and origin#20. They are in v0.2 and matter
before outside users arrive.

## Milestones

**Decided**, milestone by milestone. piquel agreed to each row.

| Milestone | What ships | Done when |
| --- | --- | --- |
| 0. Groundwork | Repository reorganization, CI by area, device sign-in in Origin Auth, the frontend experiment, the Origin format decisions | The milestones below are unblocked |
| 1. Hosted remote | One hosted node behind Origin Auth, independent recovery of acknowledged pushes and landings, the git mirror and Origin workspaces for agents in T3 Code | The Origin repository's source of truth is Origin, and GitHub is a read-only mirror |
| 2. Landing and deploys | The landing queue replacing the merge queue, checks run by hand after review, piqueld building from an Origin acceptance | sourceorigin and piqueld have moved |
| 3. Web UI | Browsing, history, change and stack views, diffs, review | piquel reviews agent changes in the UI |
| 4. Notifications and integrations | Rules over events, Discord, Linear, the T3 Code provider | piquel has stopped checking GitHub notifications |
| 5. Open to others | External contributions, organizations, GitHub import, quotas, moderation, billing | The first outside user |

SourceOrigin is a continuously deployed service. Its APIs and SDKs have
versions. In earlier planning notes, SourceOrigin v0.2 is shorthand for
milestones 0 and 1. Origin and piqueld have their own release versions.

**Decided:** milestone 1 is not split. The council suggested a private node
with static tokens first, and sign-in second. piquel works on Origin and
SourceOrigin at the same time, and does device sign-in before that part of
the platform, so one milestone is enough.

### Project roadmap

**Decided in outline.** Build [project features](projects.md) in this order.
The later stages have no assigned version.

| Stage | What ships |
| --- | --- |
| Milestones 0 and 1 | Project catalog, ownership, names and repository provisioning |
| First usable website | Project description, default README, simple sidebar and repository navigation |
| Review | Project status and the development inbox |
| Customization | Versioned homepage, settings API and guides. Dynamic Markdown can wait |
| Distribution | Individual releases, artifacts and registry links |
| Advanced distribution | Revisit [components](later.md#software-components), coordinated releases and historical workspaces |

### Milestone 0: groundwork

Nothing here depends on Origin being ready. It started on 25 November 2026,
while Origin's prototype stack was still open.

- **Sign-in for Origin.** Device sign-in (sourceorigin#68), APIs as resources
  with their own scopes (sourceorigin#71), the client credentials grant
  (sourceorigin#69), and a lookup from an account's ID to its handle
  (sourceorigin#773). All four merged on 29 November 2026.
- **The frontend experiment,** sourceorigin#774. It ran, and SvelteKit was
  chosen. See [the frontend](frontend.md#the-experiment).
- **Reorganize the repository,** sourceorigin#775. See
  [the repository](repository.md). The three rename pull requests merged on
  10 December 2026; splitting the piqueld application
  ([sourceorigin#953](https://github.com/sourceorigin-dev/sourceorigin/pull/953))
  waits for milestone 1, see
  [piqueld applications](repository.md#piqueld-applications).
- **CI by area,** sourceorigin#776. See
  [CI by area](repository.md#ci-by-area). The platform API is now in place.
- Settle the [format and snapshot details](origin.md#before-keeping-history).
  The initial encoding and test vectors have landed.
  Key rotation stays deferred.

### Agent workflow rehearsal

**Decided.** Keep a small suite of realistic agent tasks alongside the
T3 Code fork. Replay completed tasks from a known starting revision on
disposable Origin workspaces without `.git`. Run them again as the fork
and Origin evolve. GitHub stays authoritative during the rehearsal, so
the experiment never holds the only copy of real work.

**Proposed** repeatable scenario:

1. Start two T3 Code agents on separate changes from the same base. Verify
   each sees only its own edits. Include a new file and ignored build output.
2. Run the engineering standard and changed checks. Compare the selected
   files and jobs with the original task. Record every unexpected Git call
   by the tools, skills and agents.
3. Checkpoint, edit, roll back and resume one agent. Verify the other
   workspace is unchanged. Review the diff, ask for a revision and review
   just the update.
4. Push to a disposable remote, land, fetch into a fresh workspace and
   compare the resulting tree with the expected change. Clean up both
   workspaces. Turn failures into repeatable cases for the responsible API.

This tests the workflow. The separate [recovery drill](platform.md#hosting-and-backups)
must also pass before Origin becomes the source of truth.

### Milestone 1: hosted remote

- Provision the first repository through the [catalog](platform.md#the-first-catalog).
- **Depends on:** Origin's v0.1 and v0.2, and piqueld's v0.2 backup features.
- Move the Origin repository first. It is the smallest, and it makes Origin
  host itself.
- A repository moves by starting from a snapshot of its git tip. Its earlier
  history stays in git, and the mirror continues it. See
  [the git mirror](origin.md#the-git-mirror).
- Run the [agent workflow rehearsal](#agent-workflow-rehearsal) and
  [cutover tests](recovery.md#cutover-tests) before moving development.
- The mirror keeps Nix and Cargo working, and is where a fix goes when the
  node or Origin Auth is broken.
- Until milestone 2, a repository's policy requires no checks, or piquel
  issues them by hand with `origin ci run`.

### Milestone 2: landing and deploys

- **Depends on:** Origin's v0.3.
- CI does not run by itself. piquel runs checks by hand after reviewing a
  change. An automatic worker is deferred. See [CI](origin.md#ci).
- piqueld learns to build from Origin directly, told of a landing by a
  webhook. It does not go through the mirror.
- Then move the **source repositories** of SourceOrigin and piqueld to
  Origin. Both projects develop and land there. Their running services
  stay on the same infrastructure. Keep a way to build a repair from the
  git mirror while Origin or Origin Auth is unavailable.

### Milestone 3: web UI

- Render the [default project homepage](projects.md#what-visitors-see).
- Start with [incremental review](platform.md#marking-files-as-reviewed)
  across a stack of agent changes.
- The framework comes from the experiment. See [the frontend](frontend.md).

### Milestone 4: notifications and integrations

- Build the [development inbox](platform.md#notifications) and
  [project status view](projects.md#contributor-status), then
  [integrations](platform.md#integrations).
- The T3 Code provider goes here. See [T3 Code](platform.md#t3-code).

### Milestone 5: open to others

- Support [external contributions](triage.md) with public triage and
  direct follow-up pushes to admitted changes. Settle the optional
  protocol and storage design before opening submissions.
- Organizations, importing from GitHub, quotas, content moderation and
  billing. See [not discussed yet](platform.md#not-discussed-yet).
