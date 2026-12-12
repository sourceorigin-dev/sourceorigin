# What the platform needs from Origin

SourceOrigin hosts Origin by importing Origin's server library (`origin-server`,
Apache-2.0) into its own server binary (`apps/origin-host`) and plugging in
the platform catalog, Origin Auth and `sourceorigin-telemetry`. Stock
`origin serve` uses that library with local config and generic OpenID Connect. This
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
- **The storage boundary can wait.** The store's API is already close to "put,
  get and list objects". The file system shows through its directory accessors
  and its locks. With replicas dropped, drawing the boundary is a later
  refactor.

It also showed two gaps:

- **The client has no TLS.** See [operations](#operations).
- **Repositories can't be created over the API.** See
  [finding repositories](#finding-repositories).

## One node first

**Decided.** Hosting starts with one Origin node and a local volume. Replicas
are dropped for now.

piquel's notes assumed Origin servers are stateless. They are not today:

- A repository is a local directory.
- Origin refuses network file systems.
- Storage on something like S3 is listed under "Later" in the design.
- Coordination uses `flock`. That is the Unix call that locks a file for one
  process; the kernel releases the lock when the process dies. It only
  coordinates processes on the same machine. Origin uses it for target chains,
  the queue, pushes, the index, the operation log and the compactor. So two
  servers on different machines cannot share a repository.

What running more than one server would need is kept under
[more than one server](#more-than-one-server).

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

The problem: Origin's principals are names today (`user:<name>`), and they are
written into immutable records. Origin Auth handles can change. Once real
history exists this can't be fixed, so it is settled before then.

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
- **History made before signing in** is authored by the local ID, and a
  revision's author must be the caller, so it can't be pushed as it is. It is
  re-authored once, before the first push, which is only allowed while nothing
  has been shared.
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

**Open.** Origin's defaults are too open for a public host:

- Paths no rule mentions are writable by any signed-in caller.
- Without `[grants]`, everyone may land on every target except `policy`.
- With open registration, "everyone" is every Origin Account.

piquel agrees and was already thinking about a proper authorization system
inside Origin. Its design is not part of this plan yet.

**Decided** on 10 December 2026: Origin needs that system, and it is not
built before the first hosted repository. The defaults stay as they are.
Origin Auth's accounts are by invitation only for now, so "everyone" is a
short list of invited people. piquel designs the system before accounts open
to anyone. Until then, a repository is as closed as the policy its owner
writes.

Tracked in origin#50 (the design), origin#51 (repositories start closed) and origin#34
(revocable and per-repository tokens).

What is settled is where it lives. See
[permissions](platform.md#permissions): the platform does not build a second
permission system.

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

**Deferred:** rotating and recovering a key. piquel confirmed on 10 December
2026 that Origin needs it and that it is done later. A lost key freezes every repository
it orders for good, and a leaked one can land a policy that names an
attacker's key. piquel wants a rotation system, cheap enough to rotate
regularly once each repository has its own key. It needs more thought, and it
likely adds to `policy.toml`.
piqueld's backups include secrets, so the backup repository holds this key.
Tracked in origin#79.

It does not have to be settled before the first repository, though this plan
said so at first. A recovery key can be added to a repository later, by an
ordinary landing on `policy`, for as long as the authority key still exists.
Until then the protection is a copy of the node key kept offline.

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
- **`EventSink`** wakes consumers after pushes and landings. Consumers read
  the operation log from a saved cursor on startup, periodically and
  after a wakeup.
  Save the cursor after processing the batch, tolerate replay and reconcile
  with repository state if the cursor expires. A crash before notification
  must leave the work discoverable.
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

**Open.** The original plan gave `apps/origin-host` a restricted role in
the platform database. That avoids depending on the platform API for
each repository request, but couples the host to catalog migrations
and requires database connectivity and credentials in both applications.

**Proposed.** Keep the asynchronous `RepoCatalog` interface and implement
it in `apps/origin-host` through a private piqueld link to
`apps/sourceorigin`. The platform alone manages catalog SQL. Start with
three internal operations.

| Operation | Contract |
| --- | --- |
| Resolve a repository | Given project and repository slugs, return the stable catalog ID, hosting state and pinned genesis ID. The host opens the local store and checks the identity. |
| List pending creations | Return resumable work for this host with the repository ID as the provisioning key and the first administrator. |
| Complete creation | Match the creating row by repository ID, record the signed genesis ID and activate the repository atomically. Repeating the same completion succeeds. A different identity is a conflict. |

Use the existing private listener with service authentication. Repository
data flows directly between the client and the host. A piqueld link gives
network reachability to a service. Restrict its callers to the catalog
operations they need. Stock Origin needs no knowledge of this API.

For Origin's repository list, page through catalog entries and apply
Origin's read rules before returning names. Start with a live lookup
per repository request. Reuse open stores by
stable ID, while checking the current mapping and state. If the catalog
is unavailable, return a temporary failure. Measure lookup latency and
availability during a platform restart before adding any cache. A stale
entry must never let a suspended repository keep accepting writes.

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
   create a second genesis for the same reservation.
3. Record the [first policy acceptance ID](#a-repositorys-identity) and mark
   the row `active` in one transaction. This ID only exists after signing.

Only `active` serves normal traffic. A `read_only` repository still serves
reads. One that is `creating`, `suspended` or `deleting` serves neither reads
nor writes. Restarting the host resumes pending creations.

An earlier proposal was **dropped**: creating a listed repository the first
time a request names it.

### Between services

**Decided.** Internal calls between `apps/origin-host`, `apps/sourceorigin`,
SvelteKit SSR and Origin Auth use private listeners, linked through piqueld.
The [catalog access](#catalog-access) proposal uses the same links.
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
- **It reconciles.** On start, and when its cursor has expired, it compares
  each target's chain with the branch. Events only wake it.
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
- The macOS run of `origin-platform`'s conformance tests is by hand on a Mac.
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

## Releases and channels

**Decided** in outline, **deferred** in time. piquel called this very far away
and not a priority.

- A release needs no new model. It is an acceptance on a release target, plus
  statements that link artifact digests from registries.
  [Coordinating releases](later.md#project-releases) across repositories
  is deferred for design.
- piquel wants users to choose between a less stable nightly version and a
  stable release, as T3 Code does.
- For the Origin CLI and the SDKs, channels map to targets: nightly builds
  from `main`, stable builds from a release target, published as pre-release
  versions.
- For the hosted service, per-account feature flags on one version, not
  several versions running at once. That avoids the database migration
  problem.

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

**Decided.** A change can be made private, by choice. Its revisions,
description and statements are then visible only to the people it names, such
as its author and a group of maintainers. piquel wanted this already: it lets
a sensitive fix be written, reviewed and checked before the problem is public.

It is never automatic. A rule that hid every revision touching a hidden path
was proposed and **dropped**: a change in which someone touched a hidden file
by accident would vanish for everyone else.

To design: where the choice is recorded, who may be named, and what becomes
visible when the change lands. Tracked in origin#87.

## Before keeping history

**Decided.** The first permanent repository needs the five changes below.
Only adding [times](#times-on-records) changes the binary fields of existing
records. A store migration can change how a record is found on disk.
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

**Proposed** for origin#44. Use lowercase hex for subject escapes. Keep
the issuer fixed for the repository's lifetime. Keep agent and task
details out of principal IDs.

**Open before freezing the encoding.** The
[Origin hosting plan](https://github.com/sourceorigin-dev/origin/pull/232)
also flags [algorithm identifiers](https://github.com/sourceorigin-dev/origin/issues/228).
Decide whether the first encoding includes them before fixing the final
test vectors. A layout migration cannot change the bytes of signed history.

## Ignore files

**Decided.** Origin snapshots every file except `.origin` and `.git`. The
first command in a real project would record `target/`, `node_modules/` and
local env files, permanently. Origin gains ignore files and reads `.gitignore`
too. This was always a priority of piquel's and had slipped; it blocks moving
any real repository. Tracked in origin#76, in Origin's v0.1.

## Times on records

**Decided.** No record says when it was made. Every revision, statement and
acceptance gets a time. This changes the record encoding, so it goes in before
real history exists. Tracked in origin#77, in Origin's v0.1.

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
- **Retention is unchanged.** It still counts from when the node stored a
  statement, which the issuer can't choose.
- Origin reads the time through one clock, so tests can set it.

## A repository's identity

**Decided.** An acceptance names no repository, and a target's ID is the hash
of its name. Two repositories created for the same admin on one node start
with identical first acceptances. Tracked in origin#78.

Why it matters: say piquel creates `piquel/origin` and `piquel/piqueld`. Both
begin with the same policy, signed by the same node key, so their histories
begin with the very same record. If a mistake in the registry, or a restore
into the wrong directory, ever serves one under the other's name, a fresh
clone, the git mirror and piqueld's build all receive the wrong code. Every
signature on it is valid, so nothing can notice.

**Decided** shape:

- The first policy of a repository holds a random ID, in `policy.toml`. Its
  first acceptance is then unique, and that acceptance's ID is the
  repository's identity. No record gains a field.
- A clone remembers that ID beside the remote's URL, and refuses a remote
  whose first acceptance is another.
- The registry's entry carries it too, so the node can check that the
  directory it opens is the repository it was asked for.

## Erasing content

**Decided.** A host must be able to remove a leaked secret, abusive content
and personal data. An admin redacts a record: its content is dropped and its
ID is kept, so everything that refers to it still verifies. Tracked in
origin#80.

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

- **TLS for remotes.** The client is built without TLS, so the CLI can't reach
  a hosted node over HTTPS. This blocks hosting. The server can leave TLS to
  the proxy in front of it. Tracked in origin#33.
- A format version with migrations. This also applies to local repositories.
  Packs, operation log segments and the index each have a version already; the
  repository as a whole has none. Tracked in origin#56.
- A command that verifies a repository. This also applies to local
  repositories. Tracked in origin#57.
- Health endpoints and telemetry. Tracked in origin#54 and origin#55. Because
  `origin-server` uses standard `tracing` spans, SourceOrigin's
  `apps/origin-host` initializes `sourceorigin-telemetry` and sends internal
  spans straight into ClickHouse; stock `origin serve` logs structured JSON.
  See [the analytics database](repository.md#the-analytics-database).

## More than one server

**Deferred.** None of this blocks milestone 1. It is kept because the list was
worked out and agreed. Tracked in origin#65, with origin#66, origin#67, origin#68 and origin#28.

1. **A storage boundary.** Today's traits are shaped like a file system
   (`Durability`, `FileLock`, `CloneFile`). Running without local state needs
   a higher one: put and get immutable objects, compare-and-swap a reference,
   append to a log. Local disk and object storage are two implementations.
   It was first thought urgent, to be drawn before the server pull requests
   hardened. Reading the stack showed the store's API is already close to it,
   so it waits with the rest.
2. **Coordination without `flock`.** Target heads, change heads, the queue and
   the compactor become compare-and-swap objects. "One authority node" becomes
   "one authority key, any number of processes".
3. **Events that survive a change of server.** See below.
4. **Authority keys outside the process.** See
   [authority keys](#authority-keys).
5. **A local cache in front of object storage,** for hot reads. This is the
   hot and cold storage from piquel's notes. It only matters once object
   storage exists.
6. **Identity and operations.** See above.

### Events and cursors

Origin's events are pulled, not pushed. A subscriber asks for everything after
a cursor, and the cursor is a position in that node's operation log.

- The cursor is what lets a CI worker that was down for five minutes come back
  and get what it missed.
- piquel's model was simpler: the replica that handles a request fires the
  event, with no syncing. What that loses: if the subscriber is down, or the
  replica crashes between writing and sending, the event is gone. A landing
  then waits for a check nobody heard was requested.
- A cursor into one replica's log means nothing to another replica.

**Open.** A design was agreed for when replicas come: each replica writes the
event into the shared store under a time-ordered key, the cursor is the last
key seen, and readers read a few seconds of overlap again. The council showed
it can lose events. A process that pauses longer than the overlap publishes
behind subscribers that have already passed. Deduplicating by record ID is
also wrong, since several check requests can concern one record. Whatever
replaces it needs publication that is atomic with the record, a mark of how
far it is safe to read, and consumers that reconcile. Replicas are deferred,
so nothing has to be chosen now.

The replica that handled the write can still wake its own waiting subscribers
at once. That is piquel's model, used as a speed-up.

### Object storage

**Proposed,** and unverified:

- Write against the plain S3 API with conditional writes, so the provider
  stays swappable.
- Default to Cloudflare R2. It charges nothing for egress, and a code host's
  traffic is mostly clones and fetches.
- This came from memory. Support for conditional writes across providers was
  not checked, and it must be before choosing.

## Continuous backup

**Decided for hosted repositories.** A local snapshot stays on the machine
that made it. A successful push or landing means the work is durable on
the host and at an independent destination. This can start before the
general object storage work.

- **Push.** Preserve the accepted revisions, statements, change heads and
  objects needed to recover them, even if the change never lands.
  [Triage](triage.md#storage-and-admission) gives pending submissions a
  best-effort storage receipt. Admission carries the full push guarantee.
- **Landing.** Preserve the signed acceptance, its evidence, the objects
  needed to verify and restore it, and the new target head. Cover every
  target, including `policy`. Reuse immutable objects already archived by
  the push.

This costs write latency and availability. If the archive is unavailable,
the operation must wait or report that success could not be confirmed.
Reconcile interrupted writes so retrying cannot duplicate a landing or
lose a change.

On restore, replay through the archived heads. A signature proves who
signed one acceptance. Compare against the independent copy to establish
completeness, including unlanded changes. Keep writes disabled if a head
cannot be checked or a chain has a gap. See the
[recovery drill](platform.md#hosting-and-backups).
