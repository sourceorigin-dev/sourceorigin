# What the platform needs from Origin

SourceOrigin hosts Origin by importing Origin's server library (`origin-server`,
Apache-2.0) into its own server binary (`apps/origin-host`) and plugging in
the platform catalog, Origin Auth and `sourceorigin-telemetry`. Stock
`origin serve` uses that library with local config and static tokens.
Generic OpenID Connect is planned. This
page lists what Origin must gain or change for both to work, and the reasoning
behind each item.

What this page says about Origin comes from `docs/design.md` in
`sourceorigin-dev/origin`, and from reading the open stack of pull requests
for the places this plan depends on. Each item names the issue that tracks it
in that repository; [Origin's milestones](roadmap.md#origins-milestones) lists
them all.

See [the plan's overview](README.md) for what each status means.

## What the stack already has

Reading the open stack on 13 November 2026 changed three things this plan had
assumed:

- **Principals need no format change.** A principal name already accepts
  letters, digits, `.`, `_` and `-`, so a UUID fits as it is. Only where the
  value comes from changes. Earlier advice to change principals before merging
  the stack was wrong.
- **Sign-in has its seam.** `auth.rs` has an `Authenticator` trait, and its
  comment names identity providers as other implementations.
- **Storage now matters even with one writer.** The December
  [publication design](recovery.md) needs separate object storage and
  atomic replacement of the repository's `HEAD`.

It also showed two gaps:

- **The client lacked TLS.** HTTPS has since landed. See [operations](#operations).
- **Repositories can't be created over the API.** See
  [finding repositories](#finding-repositories).

## One node first

**Decided.** Start with one writable host per environment, local disk
and [independent object storage](recovery.md#hosted-storage). Local file
locks coordinate processes on one machine. Sharing a directory across
machines cannot coordinate separate writers. Defer
[multiple servers](#more-than-one-server).

## Sign-in with OpenID Connect

**Decided.** Stock Origin learns generic OpenID Connect:

- Origin validates tokens from a configured issuer and maps the token's stable
  subject to a principal.
- The hosted binary uses Origin Auth through the same authentication
  interface. Origin itself stays independent of SourceOrigin.
- Someone hosting Origin themselves can use any identity provider that issues
  access tokens Origin can check by itself.
- On SourceOrigin, every caller signs in through Origin Auth. Origin's own
  signed tokens, which its design gives to agents and CI runners, are not used
  there. Until Origin Auth can issue narrower grants (sourceorigin#90), an
  agent works with the sign-in of the person it works for.

The `origin` CLI signs in with the device authorization grant, which is
sourceorigin#68 in v0.2. Workers need the client credentials grant
(sourceorigin#69), and Origin's API is a resource with its own scopes
(sourceorigin#71).

The council found the seam in `auth.rs` narrower than this plan claimed: the
`Authenticator` trait returns only a principal, so a token would act with all
of its owner's rights and never expire. **Decided:**

- It returns the principal, the capabilities the token's scopes allow, and the
  expiry.
- A waiting landing records who submitted it, and the queue checks that
  principal's rights again when it lands. It can't depend on the token still
  being alive: Origin Auth's access tokens last five minutes, and a check can
  take longer.
- `origin login` keeps a refresh token and renews the access token as it goes.

`crates/auth-sdk` is under Apache-2.0, like Origin, so Origin could use it to
validate tokens.

Tracked in origin#45 (the authenticator) and origin#46 (`origin login`).

## Principals

**Decided.** A principal in a record is an opaque, stable ID, never a name.

Origin Auth handles can change. Origin now generates a stable local ID
and can adopt an unshared stack under the authenticated principal
([#241](https://github.com/sourceorigin-dev/origin/pull/241)).

- For OpenID Connect, the ID is the token's `sub` claim.
- **One issuer per repository.** `policy.toml` names the identity provider its
  principals come from. The issuer stays out of records, and travels with them
  because the policy does.
- **Encoding the subject.** Other providers' subjects contain `|`,
  `:` or `/`, which a principal name rejects. A subject made only of letters,
  digits, `.` and `-` is used as it is. Any other byte, and `_` itself, is
  written as `_` followed by two hex digits, and so is a leading `.`. The
  encoded name must fit in 255 bytes. Reject longer results without
  truncation. A UUID, which is what Origin Auth issues,
  passes through unchanged, so the record format doesn't change for it.
- **Workers.** A client that signs in as itself becomes `node:<id>`, where a
  person is `user:<id>`.
- For solo local use, the ID is random, generated beside the node key. It is
  not `$USER`.
- **Signing in sets the identity.** `origin login` sets who authors revisions
  for that remote. A public repository can be cloned without an account, so
  work may start before anyone signs in.
- **History made before signing in** uses the local ID. Login copies an
  unshared stack under the authenticated ID with new change IDs. Original
  drafts stay private and recoverable.
- Deleting an account becomes possible. Purging an Origin Account cuts the
  link between history and the person. A name written into immutable records
  could never be removed, since Origin has no way to erase history.
- Origin Auth must keep giving every app the same subject for an account. It
  does today, and a change would split one person into several principals.
- An Origin Account's ID is a UUID of version 7, whose first bits are the time
  it was made. Every record a person writes therefore shows when their account
  was created. That is accepted.

Tracked in origin#44.

### Display names

**Decided.** The identity provider is the only source of names, and Origin
asks it.

- The Origin server exposes a principal lookup. The CLI asks its remote, and
  the remote asks the issuer's directory.
- Origin Auth provides that directory.
- Someone hosting Origin themselves points it at their own directory, or lists
  names in the server's configuration. No standard identity provider offers
  such a lookup, so this is a contract Origin defines.
- A deleted account stops resolving.
- Offline, the CLI shows the ID, or a name it last displayed. That cache is
  only cosmetic.

**Decided:** the lookup returns what is public about a person, so it can be
public. That is the handle from the start, since handles are public already,
and what a public profile shows once profiles exist, sourceorigin#101. The deletion
promise is narrower than first written: the provider stops resolving the
account, and anyone who looked it up before may have kept the answer.

An earlier idea was **dropped**: the server keeping its own table of ID to
last-seen name, refreshed from token claims. piquel wanted something better
than a cache, with the conversion owned by the identity side.

Tracked in origin#47.

### Readable policy files

**Open.** With IDs as principals, `policy.toml` becomes unreadable:

```toml
[groups]
maintainers = ["user:0193a5c2-..."]
```

Only one idea was discussed: the CLI and the web editor accept handles and
write IDs, and show names when they print the file. piquel agreed that it
costs readability and wants it thought through more before deciding.

The options, laid out on 10 December 2026 and not chosen between:

| Option | The file holds | Trouble |
| --- | --- | --- |
| Tools translate | IDs only | The raw file and a plain diff stay unreadable. Reading it needs the lookup, so it needs the network |
| A label beside each ID | The ID and a name, where the name decides nothing | The ID repeats wherever a person appears, and a label can lie |
| Names, resolved by the node | Handles | A handle that changes owner would hand over its permissions. Not an option |
| Aliases, defined once | A `[people]` table from a short name to an ID; groups use the short names | A short name can lie, but only on the one line that defines it |

**Proposed:** aliases. The file reads well raw, offline and with any identity
provider, and a reviewer or a tool has one line per person to check against
the lookup. The tools still accept a handle and write that line. Its cost is
that a chosen name stays in the policy's history after an account is deleted.

Tracked in origin#48.

## Authorization

**Decided.** Origin enforces repository access. SourceOrigin provides
the [management interface](platform.md#permissions). Origin checks three
things separately.

| Question | What decides it |
| --- | --- |
| Who is calling? | For authenticated callers, the [principal's stable ID](#principals). |
| What may they do? | Current repository policy grants capabilities. Credentials can narrow those grants and can never expand them. |
| May they know about this change? | The current [change audience](#private-changes) restricts ordinary access independently of capabilities. |

Policy governs who may create private work, manage its audience and
perform each operation. Membership alone grants no path access, review,
write or landing rights. Even an administrator who can read every path
needs audience membership for ordinary access to a private change.
The [full-history grant](#full-repository-history) is a separate exception
for historical inspection.

**Open.** Group identity and name reuse, per-change delegation and new
policy defaults still need design. The existing defaults are too open
for a public host.

- Paths no rule mentions are writable by any signed-in caller.
- Without `[grants]`, everyone may land on every target except `policy`.
- With open registration, "everyone" is every Origin Account.

Keep the existing defaults for the first hosted repository while Origin
Auth accounts are invitation only. Settle the remaining authorization
rules before opening registration. Until then, a repository is as closed
as the policy its owner writes.

Tracked in origin#50 (the design), origin#51 (repositories start closed) and origin#34
(revocable and per-repository tokens).

### Full repository history

**Decided, 24 December 2026.** Start with one capability for inspecting
all committed repository activity. The proposed name is `history.full`.
The repository owner grants it explicitly. Ordinary repository
administration and file read access do not confer it.

> **Warning.** Anyone granted full history can inspect private changes,
> their participants, reviews and related metadata, even if the change
> never named them. This includes retained activity from **before the
> grant**. File contents still require separate read permission.

Run history queries and historical diffs on the repository authority.
Check the current grant on each request, including subsequent pages.
Revocation ends access through this capability even to older activity.
Apply current path permissions to file contents and diff hunks. Honor
retention and redactions throughout.

Return [committed facts](recovery.md#recording-activity) through the
history API. Keep ordinary sync unchanged. The grant provides no access
to credentials, unpublished candidates, raw storage or transaction-chain
exports. Trusted operator replication requires separate authorization.
Defer a narrower, filtered history capability.

## Authority keys

**Decided.**

- Reading the node key is an Origin feature, and Origin already does it: the
  key is a file.
- piqueld mounts the key as a secret, as it does for Origin Auth's keys.
- The key does not go in a SourceOrigin database. Stock Origin would then
  depend on the platform, and a database leak could forge acceptances.
- One node key covers every hosted repository. That is the trade-off.
- Every environment has its own node and its own key: production, staging and
  each preview start from scratch.
- **Deferred:** a key per repository, which would shrink what one leaked key
  can do. Tracked in origin#72.

Keep an offline recovery copy of the authority key and test restoring
it before moving development. Encrypt backups that include secrets.
**Deferred** (origin#79) are rotation and recovery after loss of every
copy. A separate recovery key could be authorized by landing a policy
change while the original key is still available.

## Finding repositories

**Decided** (10 December 2026): split Origin's server into an Apache-2.0
library crate (`origin-server`) parameterized by clean Rust traits instead of
running stock `origin serve` as a black-box binary behind an HTTP registry:

- **`RepoCatalog` (async trait):** resolves a two-segment `{namespace}/{repo}`
  name (e.g. `sourceorigin/origin`, `piquel/dotfiles`) to an
  `Arc<OriginService>` and repository state (`active`, `read_only`,
  `suspended`). Fixed two-segment routes (`/api/v1/repos/{namespace}/{repo}/...`)
  eliminate variable-segment prefix collisions.
- **`Authenticator` (async trait):** validates bearer tokens into a `Caller`
  with principal, capabilities and expiry.
- **`EventSink`** wakes the internal event reader after publication.
  Check for [visible events](#events-and-cursors) on startup, periodically
  and after a wakeup. Reconcile with current state when resumption fails.
- **Stock `origin serve`** stays a thin binary in `sourceorigin-dev/origin`
  wiring `origin-server` to local disk, a static file catalog and generic OIDC.
- **SourceOrigin's `apps/origin-host`** imports `origin-server` and plugs in
  the hosted `RepoCatalog`, `auth-sdk` as
  `Authenticator` and `sourceorigin-telemetry` as the `tracing` subscriber.
  PostgreSQL commits catalog changes. Initializing a store on disk is a
  separate operation. Internal spans flow straight into ClickHouse.

An earlier design was **superseded** on 10 December 2026: running stock
`origin serve` as a separate binary polling an HTTP registry with a 30-second
cache and two staleness limits (origin#53) plus a private HTTP create listener
(origin#84). The crate boundary keeps Apache-2.0 self-hosting intact while
deleting that entire layer of accidental complexity.

### Catalog access

**Decided.** Keep the asynchronous `RepoCatalog` interface and implement
it in `apps/origin-host` through a private piqueld link to
`apps/sourceorigin`. The platform alone owns the PostgreSQL credentials,
catalog queries and migrations. This supersedes direct database access
from the host. The following internal operations support lookup and
resumable provisioning and [publication](recovery.md#publishing-a-change).

| Operation | Contract |
| --- | --- |
| Resolve a repository | Given project and repository slugs, return the stable catalog ID, hosting state and pinned genesis ID. The host opens the local store and checks the identity. |
| List repositories | Page through catalog entries. Origin applies the caller's read permissions before returning names. |
| List pending creations | Return resumable work for this host with the repository ID as the provisioning key and the first administrator. |
| Complete creation | Match the creating row by repository ID, pin the verified policy genesis ID, set the initial durable `HEAD` and activate atomically. A retry verifies the original completion without resetting the current tip. |
| Read or advance `HEAD` | On the private host link only, read the current transaction hash or atomically replace an expected hash for the same writable repository. Recheck hosting state at publication. |

Use the existing private listener with service authentication. Repository
data flows directly between the client and the host. A piqueld link gives
network reachability to a service. Restrict each caller to the operations it
needs. Stock Origin needs no knowledge of this API.

Start with a live lookup per repository request. Reuse open stores by
stable ID and check the current mapping and hosting state on every
lookup. If the catalog is unavailable, return a temporary failure.
Measure lookup latency and availability during a platform restart before
considering a catalog cache. A stale entry must never let a suspended
repository keep accepting writes.

### Remote addresses

**Decided.** People use `sourceorigin.dev/<project>/<repo>` for the
repository. Standard Origin clients should be able to use the hosted
Origin API without a SourceOrigin SDK. The Origin client already adds
`/api/v1/repos/`. Its remote parser currently takes only the last segment
as the repository. The planned two-segment routes need the parser and
the SDK to agree on the namespace and repository (origin#53).

**Decided in outline.** Give the node its own hostname and make remote
discovery an optional Origin client feature that any host can use.
The discovery path and document format remain open.

1. For `https://sourceorigin.dev/sourceorigin/origin`, look up a small
   public document at `https://sourceorigin.dev/-/origin`. It advertises
   the server base `https://origin.sourceorigin.dev`. The path is an
   example for discussion.
2. The SDK constructs requests such as
   `https://origin.sourceorigin.dev/api/v1/repos/sourceorigin/origin/targets`.
   Send all repository traffic directly to that host. Save the resolved
   base alongside the original address and pinned repository identity.
3. Keep direct remotes such as
   `https://origin.sourceorigin.dev/sourceorigin/origin` usable without
   the site. A host without discovery serves its own API as usual.

Discovery needs no credentials. Resolve the destination before signing
in. Never forward a credential for the site to a different host. A
changed destination must not silently replace the pinned repository.
Define bare hostname shorthand separately so local paths remain usable.

### Portable metadata

**Decided.** Keep `policy` for authority and permissions. An optional,
ordinary `meta` target holds portable repository information such as a
description, homepage and eventually content for a repository landing
page. Each target can have its own editors and review requirements.
Repositories work without `meta`.

The host can read [explicit repository overrides](triage.md#hosted-limits)
from `meta`. SourceOrigin owns its rate limits, defaults and counters.

**Dropped.** Renaming `policy` to `meta` and combining the two would tie
description edits to the policy chain. The target's name affects genesis
and each acceptance names the policy acceptance in force.

**Open.** The file format and fields, including whether `repository.toml`
should name the default target. Clones must be able to find a default
without first checking out that target.

### Creating a repository

**Decided.** Creation is explicit and can resume after a crash.

1. Reserve the name, a stable catalog ID and the first admin in PostgreSQL
   with state `creating`.
2. Have `apps/origin-host` initialize the store once for that reservation.
   On retry, resume unfinished work or verify the existing result. Never
   publish a second genesis for the same reservation.
3. Store the initial transaction and its dependencies at both destinations.
   Atomically pin the [first policy acceptance ID](#a-repositorys-identity),
   install the initial `HEAD` and mark the row `active` in PostgreSQL.

Only `active` serves normal traffic. A `read_only` repository still serves
reads. One that is `creating`, `suspended` or `deleting` serves neither reads
nor writes. Restarting the host resumes pending creations.

An earlier proposal was **dropped**: creating a listed repository the first
time a request names it.

### Between services

**Decided.** Internal calls between `apps/origin-host`, `apps/sourceorigin`,
SvelteKit SSR and Origin Auth use private listeners, linked through piqueld.
The host uses the same links for [catalog access](#catalog-access).
The node emits telemetry directly to ClickHouse.

## The git mirror

**Decided.** A one-way mirror from Origin to git is built first, ahead of the
web UI.

- It is a small worker. For every acceptance on a target it mirrors, it writes
  a git commit and pushes it.
- Its purposes are Nix flakes, Cargo git dependencies and a copy of what
  landed. It is the way out while Origin's on-disk format is unstable.
- It is not there to keep GitHub Actions. piquel wants off GitHub Actions as
  fast as possible.
- It is not how piqueld deploys. piqueld will read Origin directly.
- It is the fallback when the node or Origin Auth is broken: the fix is pushed
  to the mirror with git, and piqueld builds from there.
- A full two-way bridge can wait.
- By [the integrations rule](platform.md#integrations) it is an Origin plugin.

**Decided** after the council's review:

- **Only chosen targets.** It mirrors the targets it is told to, and never
  `policy`.
- **It continues the git history that exists.** A repository that moves to
  Origin starts from a snapshot of its git tip. If the mirror then pushed its
  own commits to the same branch, they would share nothing with the old ones:
  the push would have to be forced, and every commit pinned in a `Cargo.lock`
  or a `flake.lock` would fall off the branch. So the mirror's first commit
  takes the branch's current head as its parent, and the branch only moves
  forward.
- **The same acceptance always gives the same commit.** The commit is a pure
  function of the acceptance: its tree, its [time](#times-on-records) and
  fixed formatting. A mirror can then be rebuilt, and colocated mode can
  compute the same commit locally.
- **Authors are IDs.** A commit's author is derived from the principal's ID,
  never from a display name, so deleting an account still unlinks the person.
- **It reconciles.** On startup, cursor expiry or a change in effective
  access, compare each visible target's chain with the branch. Events
  prompt the mirror to check for changes.
- **It is not a backup of the repository.** It holds no changes in progress,
  reviews, check results or signatures.
- **Hidden paths come later.** Git can't hold an entry whose content is
  withheld, so [hidden paths](#hidden-paths) are built once a project no
  longer needs its mirror.

Tracked in origin#58. The two-way bridge stays origin#32, and bringing a git
repository's history into Origin is origin#82.

## Colocated mode

**On hold** (10 December 2026). A working copy that is both an Origin workspace
and a git worktree, so tools that expect git keep working during the move.
piquel first decided for it, then put it on hold pending measuring how deeply
T3 Code depends on git: maintaining a live `.git/index` synchronizer inside
Origin is high complexity for read-only git access, and a T3 Code fork with
native Origin workspace support may avoid needing colocated mode altogether.

The design already reserves both `.origin` and `.git` as names that are never
stored.

How it works:

1. The folder holds both `.git/` and `.origin/`. Each tool ignores the other's
   directory.
2. Origin is the source of truth. Nobody commits with git.
3. The [git mirror](#the-git-mirror) gives each acceptance a git commit.
4. Whenever Origin moves the working copy, it points git's `HEAD` at the
   mirrored commit of what the change is based on. It doesn't touch files.
5. It also rewrites git's index to match. Git compares files with its index,
   its own list of what the last commit holds, so moving `HEAD` alone would
   make `git status` report changes that aren't there.
6. `git status` and `git diff` then show exactly the current change's edits.
   Cargo, Nix and a tool's diff view see an ordinary git repository.

Its limits:

- It gives tools read access through git, not write access. A tool that
  commits, pushes a branch or opens a pull request still writes something
  Origin ignores. So T3 Code's diff views would work, and its pull request
  workflow would still need the [provider](platform.md#t3-code).
- A change stacked on another change is based on a revision, not an
  acceptance. The mirror would have to write local commits for revisions too.
- Nix flakes only see files git tracks, so Origin would have to mark new files
  as intended to be added.
- Origin keeps two stores and converts on every move. An earlier comparison
  with jj was dropped: jj colocates cheaply because its store is git.

**Update, 12 December 2026.** T3 Code uses Git worktrees for thread creation
and rollback. The first migration uses a [workspace adapter](platform.md#t3-code)
in the fork. Reconsider origin#59 only if the
[rehearsal](roadmap.md#agent-workflow-rehearsal) finds another need for it.

## CI

**Decided.**

- CI does not run by itself at first. An automatic worker is out of scope for
  the beginning, and there is no CI engine with runners.
- Checks are run by hand, with `origin ci run`, and only after a change has
  been reviewed. Nothing then runs code nobody has read.
- Accounts are by invitation only for now. Until Origin's
  [authorization system](#authorization) lands, only invited accounts exist,
  and a repository is as closed as the policy its owner writes.
- Run the `origin-os` conformance tests by hand on a Mac.
  `origin ci run` still issues a statement, so a manual run leaves evidence.
- **Deferred:** `origin ci worker`. When it comes, it runs in a sandbox with
  no access to a person's files or credentials. A check runs the candidate's
  build scripts, so a worker on someone's own machine would hand that machine
  to whoever may land.
- **Deferred:** another CI system as a statement issuer through the mirror. It
  runs on the mirrored commit and posts its result back with
  `origin annotate`. That is how Buildkite or Depot would be integrated.

How this repository's CI maps onto `checks.toml` is in
[CI by area](repository.md#ci-by-area).

## Statements about a change

**Decided.** Origin supports a stable `ChangeId` directly as a generic
statement subject. Use it for a fact about the change as a whole, such
as a [shareable report link](triage.md#report-links). The same statement
applies when a new revision arrives or the change has several heads.
There is no need to select a head or copy the statement onto each revision.

**Open.** The [subject encoding](roadmap.md#statement-subject-compatibility)
and whether to migrate existing kinds such as abandonment.

### Independent statements

**Decided.** One issuer can make several independent statements of the
same kind about the same subject. Expose three operations in the CLI
and SDK.

- **Issue** a new statement without superseding any other statement.
- **Replace** a statement by ID with a new statement that supersedes it.
- **Withdraw** a statement by ID with a retraction that supersedes it.

Only the original issuer can replace or withdraw its statement. Each
operation adds an immutable record with its own ID and issuer. The
originals and their supersession history remain available. Other
independent statements stay active. Keep automatic replacement as a
convenience for repeated results such as CI runs.

Existing statement IDs and supersession links suffice. Multiple claims
need no extra fields or separate relationship model. Each consumer,
including landing policy, decides how to interpret the active claims.

**Open.** The exact CLI syntax.

### Landing requirements

**Decided.** Origin evaluates two independent kinds of landing rule
against active, applicable evidence. Both match the subject, statement
kind, verdict and permitted issuer.

- Every `require` rule must be satisfied.
- Any statement matching a `block` rule prevents landing, even when all
  requirements are satisfied.

All other evidence is informational for landing. Permission to approve
gives no implicit veto. For example, Alice and Bob are maintainers.
Alice approves and Bob requests changes. If one maintainer approval is
the only requirement, Alice's approval suffices. If policy also blocks
on a maintainer's failed review, Bob's objection prevents landing.

Either rule can explicitly apply to a change via its stable `ChangeId`.
An issue link or product approval can satisfy a requirement across
revisions. A security hold can block the whole change across revisions
without requiring security approval for every landing. The issuer
defines what these statements mean.

Code reviews and checks keep their existing coverage and promotion
rules. A new revision still needs evidence covering its implementation.
Origin never falls back to a change statement when that evidence is
missing. SourceOrigin owns the [conversation about a review](platform.md#data-lives-in-origin).

Recheck both kinds of rule in [publication order](recovery.md#publishing-a-change),
including when a queued landing retries. If the only qualifying statement
was withdrawn before the landing, the requirement is unmet. Record the
statement IDs relied on in the signed acceptance. A later withdrawal
leaves that acceptance and its evidence list intact.

**Conflicting verdicts from one issuer.** If the same issuer has both
an active `PASS` and an active `FAIL` for the same subject and statement
kind, that issuer cannot satisfy the corresponding landing requirement.
Keep both statements active regardless of arrival order or timestamps.
The issuer must withdraw or explicitly replace statements by ID until
the conflict is gone. Then evaluate the remaining active evidence against
the requirement. Other subjects and kinds are unaffected.

**Deferred to implementation.** Exact policy syntax, verdict choices
and remaining details.

## Deploys

**Decided.**

- piqueld builds from an Origin acceptance. Tracked in origin#64.
- piqueld learns of a landing through a webhook. Webhooks are an Origin
  plugin, origin#24, moved to Origin's v0.3 for this.
- A deploy is recorded as a statement on the acceptance of `main` that was
  deployed. That needs no new Origin feature, only a convention, tracked in
  origin#63.
- Environments stay in piqueld, as with git today: `main` builds staging, and
  production is promoted from staging. `infra/piqueld.toml` already says
  `promote_from = "staging"`.

**Dropped:** making `production` a target, so that promoting would be
`origin land --from main --onto production`. It would duplicate what piqueld
does, and people could land on production by accident. The policy rule it
needed, a target that accepts landings only from another target, was
origin#70 and is closed.

## Releases

**Decided.** [Publish Origin](roadmap.md#distributing-origin-to-the-other-projects)
as one sequence of numbered releases. Each release follows the
[compatibility policy](roadmap.md#revision-compatibility). SourceOrigin
rolls out features per account and versions its public APIs and SDKs.

When Origin hosts releases, an acceptance on a release target identifies
the source. Statements link artifact digests from registries.
[Coordinating releases](later.md#project-releases) across repositories
is deferred for design.

## Hidden paths

Origin's path rules can make part of a repository unreadable. That covers the
case from piquel's notes of a closed monorepo with public SDKs, in one
repository. Access control stays inside a repository: piquel has no intention
of building something like submodules, so the public part is not a separate
repository.

**Decided:**

- **Only folders can be hidden.** A reader gets a hidden folder's name and its
  hash and nothing under it. The children aren't needed to recompute the
  parent's hash, so they are not sent.
- **Every hidden folder holds a random nonce file,** so its hash can't be
  guessed.
- Origin saves the hidden folders with their hashes. It ignores whatever is on
  disk at those paths and uses the saved hash.
- So a project can keep a private folder of env files. An outside contributor
  creates their own there, and it never shows up in diffs.
- This matches the rule Origin already has: a revision can have no effect on a
  path its writer can't write.
- **Built after the mirror.** Git can't hold a withheld entry, so this waits
  until a project no longer needs its [git mirror](#the-git-mirror).

Why not single files: BLAKE3 is secure, and nobody can turn a hash back into
content. But anyone can hash a guess and compare. That confirms content with
few possibilities, such as `DEBUG=1`, a short token or a file copied from an
open project. A reader can also see when a hidden file changes, and whether
two are equal. A nonce in a folder defeats all three.

The descriptions, reviews and check output of hidden code stay readable to
everyone who can see a change. Hiding them is a choice made for each change:
see [private changes](#private-changes).

**Decided:**

- Gaining read access later is a sharp edge. A local folder then sits where
  the real one wants to go. Origin refuses and asks. It does not overwrite
  the local files, and it does not record them as edits. An option overrides
  the refusal: it takes the real folder and replaces the local one.

Tracked in origin#71.

## Private changes

**Decided.** When creating a private change, commit its audience and
first records in one atomic [publication](recovery.md#publishing-a-change).
No reader can observe the records before their audience applies. Record
later audience changes in private repository transactions. Rebuild the
current audience from committed decisions. Inviting or removing a reviewer
leaves portable revision IDs unchanged.

By default the change's confidentiality covers its revisions, descriptions,
statements, reviews, CI results, logs and attachments, landing requests
and events. SourceOrigin applies the same default to discussions about
the change. Apply [current permissions](#authorization) to every
read and action. Ordinary callers outside the audience must learn nothing
about the change's existence.

**Confidentiality exception.** [Full-history readers](#full-repository-history)
can inspect its committed activity and reviews even if they were never
named and received the grant later. Explain this before someone makes a
change private.

**Dependencies.** If public change B depends on private change A, even
B's snapshot or a link in its stack could reveal A. Reject publication
if it would expose a dependency to someone who cannot access it. Only
reconsider publication once a separate action makes sharing safe. Apply
this rule to stacks, reviews, statement promotion, exports and notifications.

**Hosting trust.** The hosting authority is trusted to read and process
hosted contents in plaintext. Origin does not require end-to-end encryption
that hides contents from the authority. The storage encryption design
remains open.

**Dropped.** Automatically making a change private when it touches a
hidden path could make an accidental edit disappear from other readers'
views. Authors choose privacy explicitly.

### Managing an audience and disclosing a change

**Decided, 25 December 2026.** Repository policy grants two independent
permissions. Managing participants covers both adding and removing them.
Making the [entire change public](#landing-for-a-wider-audience) requires
separate disclosure authority. Each permission has two scopes. The
capability names below are illustrative.

| Action | Changes the caller created | Any change the caller can ordinarily access |
| --- | --- | --- |
| Add or remove participants | `audience.manage.own` | `audience.manage` |
| Make the whole change public | `disclose.own` | `disclose` |

Both scopes require current ordinary access, even for the creator.
Neither permission grants visibility. The [full-history grant](#full-repository-history)
alone cannot satisfy this check. Enforce credential limits, file
permissions, redactions and dependency checks for both actions.

### Group audiences

**Decided, 25 December 2026.** A private change's audience can name
individual principals and repository groups. Each entry independently
grants audience membership. Record the group itself and check its current
members whenever someone requests access.

Joining a group gives the new member audience access to all retained
history still shared with that group, including changes that have landed
or been abandoned. Leaving removes only that group's grant. A direct
entry or membership in another listed group still qualifies the caller.

> **Warning.** Anyone who can edit group membership can share earlier
> private activity with future members by adding them to the group.

Current [capabilities and file permissions](#authorization), redactions
and the [full-history exception](#full-repository-history) still apply.
When effective access changes, consumers [reconcile visible state](#consumer-progress).

### Landing for a wider audience

**Decided.** Reject a direct landing if any reader of the target lacks
permission to see the change. A signed acceptance references revisions
and evidence. Landing never implicitly discloses private work. Origin
supports two ways to publish a result to a wider audience.

1. **Disclose the entire change.** Check the caller's
   [disclosure authority](#managing-an-audience-and-disclosing-a-change).
   Verify that the wider audience can access all dependencies. Explicitly
   share the whole change, including earlier revisions, review decisions,
   change discussions and CI output. Keep [confidential report links](triage.md#report-links)
   and report discussions private. The original change can then land
   under ordinary policy.
   Current file permissions and redactions still apply.
2. **Create an independent change.** Start a new change from an existing
   result, with a new identity, a base the intended audience can read and
   a description safe to share. Its portable records must contain no
   private references or evidence. The new change goes through ordinary
   policy, review, checks and landing. Creating a change from a result
   is a general Origin operation, also available for public work.

For example, if private change A contains three attempts at a fix and
the author creates public change B from the third, public readers see
only B, its own review and checks, and its normal acceptance on `main`.
A's history and its relationship to B remain confidential. Preserve the
relationship for authorized readers. Neither path requires selective
disclosure or a special landing format. Tracked in origin#87.

### Derivation links

**Decided.** When creating an independent change, Origin can record one
optional effect in the private transaction that publishes it. The effect
links the exact source revision ID to the destination's initial revision
ID. `ChangeDerived` is an illustrative name. Rebuild both directions of
the link from committed history. In the example above, B1 still points
back to A3 after the author publishes A4.

The link is informational only. It creates no ancestry or dependency,
has no effect on merging or landing, and carries over no reviews or
evidence. The destination's portable records contain no private references.

Show the link in either direction only to ordinary callers who can
currently see both revisions. If even one revision is hidden, omit
every indication of the relationship, including counts, placeholders
and events. Explicit [full-history queries](#full-repository-history)
retain their exception for historical inspection. File permissions
still apply.

When publishing the destination, an authorized caller may explicitly
send a local link to the intended hosting authority. The authority must
know both revisions, counting the destination being published. If included,
commit the link atomically with the destination. Never forward a local
link automatically to unrelated remotes.

## Before keeping history

The five prerequisites below landed in [#237](https://github.com/sourceorigin-dev/origin/pull/237),
[#240](https://github.com/sourceorigin-dev/origin/pull/240),
[#241](https://github.com/sourceorigin-dev/origin/pull/241) and
[#250](https://github.com/sourceorigin-dev/origin/pull/250).
A store migration can change how a record is found on disk.
Changing its encoded bytes changes its ID and every reference to it.

| Issue | What to settle before the first snapshot or landing |
| --- | --- |
| origin#76 | [Ignore files](#ignore-files) determine which files enter history. |
| origin#77 | Revisions, statements and signed acceptances carry [times](#times-on-records). |
| origin#44 | [Principals](#principals) use stable IDs under one issuer per repository. |
| origin#78 | Clients pin the [first policy acceptance](#a-repositorys-identity), even when cloning only the tips. |
| origin#56 | A [store version](#operations) lets clients and servers recognize layouts they can open or migrate. |

**Decided for the first implementation.**

- Use Git's pattern rules for both `.gitignore` and `.originignore`. Read
  nested files, giving `.originignore` precedence at the same depth. Keep
  tracking files already in the base even when a new pattern matches.
- Append the time to each record body using Origin's existing little-endian
  `u64` encoding. Commit canonical test vectors for the bytes, IDs and
  signatures. Allow five minutes of future clock skew on incoming
  revisions and statements.
- Clones, replicas and restores keep the original identity. An independent
  fork with its own authority gets a fresh genesis. It can separately
  reference the history it came from.
- Start the repository layout at version 1. Refuse unknown versions and
  unversioned prototypes. Tell the operator how to recreate a disposable
  prototype. Migrations between known layouts must resume after a crash.
  Keep the canonical record encoding independent of the layout. Old signed
  records must remain readable and verifiable with their original IDs.

Subject escapes use lowercase hex. The repository fixes its identity
provider in the founding policy. Agent and task details stay out of IDs.

Origin writes an algorithm byte before binary public keys and signatures.
It assigns `01` to Ed25519 and rejects unknown tags. The
[canonical vectors](https://github.com/sourceorigin-dev/origin/blob/main/crates/origin-shared/src/object/vectors.txt)
cover the initial encoding. Check extensions against these vectors.

## Ignore files

Origin reads nested `.gitignore` and `.originignore` files. A new pattern
can exclude untracked build output while files in the base remain tracked.

## Times on records

Revisions, statements and signed acceptances carry timestamps.

**Decided** shape:

- **One type:** milliseconds since the Unix epoch, in UTC, as an unsigned
  64-bit integer. Seconds would tie the many revisions an agent writes within
  one second. No time zone is stored: it would reveal where the author is,
  and a viewer shows times in its own zone.
- **An acceptance's time is the authority's,** and its signature covers it. It
  is never earlier than the acceptance before it: when the clock has gone
  backwards, the authority uses the previous time. A target's history is then
  in order by time, and so are the git mirror's commits.
- **A revision's or statement's time is its author's claim.** A node refuses
  one that is more than a few minutes in the future. It accepts old ones,
  since work done offline is pushed later.
- **Files carry none.** Blobs, trees and attachments are named by their
  content alone, so identical content stays one object.
- **A promoted statement has its own time,** when it was promoted. Its
  original keeps its own, and the rule that a promotion equals its original
  doesn't compare times.
- **Retention** counts from when the node stored a statement, which the
  issuer can't choose. [Expiry](recovery.md#expiry-and-redaction)
  releases that statement's attachment reference and preserves the statement.
- Origin reads the time through one clock, so tests can set it.

## A repository's identity

The first policy acceptance identifies the repository. This lets a client
detect a restore into the wrong directory even when the same node signs
both repositories' histories.

**Decided** shape:

- The first policy holds a random 32-byte `repository_seed` in
  `policy.toml`. Pin the ID of the first **published** policy acceptance.
  Compute it from the unsigned canonical acceptance bytes and verify
  the [detached signature](recovery.md#publishing-a-landing) under the
  founding policy.
- A clone, including a shallow clone, remembers that ID beside the
  remote's URL and refuses a different genesis. A missing or invalid
  signature fails verification even when the acceptance ID matches.
- The registry's entry carries it too, so the node can check that the
  directory it opens is the repository it was asked for.

## Erasing content

**Decided.** A host can redact content such as leaked secrets, abusive
material or personal data. Preserve record IDs and leave individual
filenames and structural metadata unchanged. Tracked in origin#80.

**Selecting historical file versions.** Within the history the administrator
selects, collect the distinct content IDs of the file's versions. Follow
explicit file renames (`Rename`) automatically. If a rename is ambiguous,
ask the administrator to choose in the preview. Deletion ends that file's
history. Include a later file at the same path only if explicitly selected.

A revision recipe's `Move` transfers lines between files. Suggest the
destination for inspection in the preview. Moving lines alone never
selects the whole destination file for redaction.

Show where else the selected content is shared, respecting current access
to paths and history. Require the administrator to confirm the resolved
set of object IDs before publication. Publish only the confirmed set.

**Tree redaction.** By default, withhold the selected tree's listing,
including the names inside it, and block traversal through it. Deny
direct retrieval of a descendant by ID if the caller's only authorized
route went through that tree. A shared child remains accessible through
an independent reference the caller can still read.

**Recursive redaction.** Require an explicit choice and preview the
impact before committing, including references outside the selected
tree. This option redacts the tree and every descendant object across
the repository, including shared content.

**Lifting a redaction.** Commit the redaction and any later lift as
separate operations. Keep both in history. A lift alone restores nothing.
Origin need not retain the bytes to allow a lift.

Once all applicable redactions are lifted, deliberately reintroducing
the identical object makes it available through all its historical
references, subject to current permissions, other active redactions
and retention. References need no separate generations. [Recovery](recovery.md#expiry-and-redaction)
cannot reintroduce an object on its own.

**Open.** The redaction CLI and exact encoding remain to be designed.

piquel also asked for a policy setting that stops some users from issuing
some statements, such as check results from someone who is neither an admin
nor a CI worker. Origin has it: the `annotate` capability is granted by kind.
What is wrong is the default, which grants `annotate *` to everyone. Closing
the default is origin#51.

## Diffs

**Decided.** A review UI needs the diff of a change. The API serves trees and
files, not diffs, so Origin gains an endpoint that returns the diff between
two records, streamed file by file. Tracked in origin#81.

## Operations

**Decided.** Mostly for the server:

- **TLS for remotes.** The CLI and SDK support HTTPS. The proxy in front
  of the server can terminate TLS.
- **Store layout.** Origin writes version 1 and refuses unversioned
  prototypes and unknown versions. The first migration can wait for a
  second supported layout.
- A command that verifies a repository. This also applies to local
  repositories. Tracked in origin#57.
- Health endpoints and telemetry. Tracked in origin#54 and origin#55. Because
  `origin-server` uses standard `tracing` spans, SourceOrigin's
  `apps/origin-host` initializes `sourceorigin-telemetry` and sends internal
  spans straight into ClickHouse; stock `origin serve` logs structured JSON.
  See [the analytics database](repository.md#the-analytics-database).

## More than one server

**Deferred.** Running multiple writable servers still needs coordination
and safe access to the authority key (origin#65). The first host already
needs independent storage and durable publication.

### Object storage

**Decided.** Use provider-independent immutable storage for the second
copy. The platform owns the atomic tip update separately. See
[hosted storage](recovery.md#hosted-storage).

## Events and cursors

**Decided, 24 December 2026.** Events are incremental notifications
derived from committed transactions. A revision, statement, target
advance or check request can prompt a consumer to act. For example, a
CI worker checks whether a requested check is still needed before
starting it. The [history API](#full-repository-history) serves historical
queries separately.

### Resuming a subscription

1. Return a fresh, randomized, fixed-size opaque continuation token on
   every event page, including empty polls after no writes or only hidden
   writes. Use authenticated encryption. Keep the cursor stateless on
   the server and its operational keys outside the disposable SQLite index.
   A restart or index rebuild preserves each cursor's position and expiry.
2. Bind the token to the repository, caller and filter.
   Reject tampered tokens and mismatched bindings. A cursor grants no
   permissions. Check current access on every request and throughout a
   long poll, including immediately before returning events.
3. Resume at the exact next position in committed order. If a page ends
   between two events from one transaction, return the remaining matching,
   visible events from that transaction first. Keep transaction hashes,
   internal log positions and generations out of public event and page fields.
4. Treat an internal wakeup as a reason to check again. If only hidden
   activity occurred, continue waiting under the same deadline. A caller
   must learn nothing about that activity from an early response, token
   length, token equality or pagination metadata.

### Cursor lifetime

**Decided.** Each host can configure the lifetime of its event cursors.
The default is **30 days from issuance**. Every successful poll returns
a new cursor with its own full window, including an empty poll. Previously
issued tokens keep their original expiry. Neither visible nor hidden
activity changes when a cursor expires. Support for cursors that never
expire is undecided.

For example, an empty poll 29 days after the first cursor was issued
returns a cursor valid until day 59 under the default. The first cursor
still expires on day 30. Both remain subject to current access checks.

### Consumer progress

**Decided, 24 December 2026.** A valid cursor resumes at the precise
next position in committed order. Process each page before saving its
continuation token, even for an empty page. Tolerate redelivery if a
consumer stops after acting but before saving progress. A fresh token
alone says nothing about whether work occurred.

Cursors can expire. After expiry or a change in effective access,
reconcile against the state the caller can currently see, then resume
incremental notifications. For example, a returning CI worker checks
which requests are still pending. A check requested and satisfied while
the worker was offline may no longer need any action.

Origin does not guarantee indefinite replay of every notification.
Retain committed repository history independently of cursor expiry,
subject to retention and redaction rules. [Historical inspection](#full-repository-history)
can show the recorded approval or check result without reproducing
every transient request that led to it.

**Engineering choice.** Choose an event ID encoding that lets consumers
recognize redelivery and distinguish multiple requests for the same record.

## Continuous backup

**Decided.** Every acknowledged hosted write must survive loss of the
primary. This covers unlanded work, evidence, queue changes and signed
landings on all targets. See the [publication protocol](recovery.md#publishing-a-change)
and [cutover tests](recovery.md#cutover-tests).
