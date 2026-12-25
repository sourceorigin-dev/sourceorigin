# Publication and recovery

**Decided, 23 December 2026.** A hosted repository must survive the loss
of its primary volume without losing any acknowledged write. This includes
an unlanded draft, its reviews and the result of a request whose reply was
lost. Keep GitHub authoritative until the [cutover tests](#cutover-tests)
pass.

## What makes a write visible

Each repository instance has one mutable `HEAD`. Its value is the hash of
the latest immutable, canonically encoded `Transaction` object. Following
predecessor hashes reaches the first transaction. The chain orders
committed operations. One [publication](#adaptive-group-commit) can
add several transactions to the chain. It needs no separate log,
sequence numbers, segments or stored metadata trees.

| Value | What it identifies |
| --- | --- |
| First published policy acceptance ID | The [repository identity](origin.md#a-repositorys-identity) pinned across clones and restores |
| Revision or statement ID | One portable record, independent of how each instance learned about it |
| Acceptance ID | Hash of the unsigned canonical acceptance bytes for one landing step |
| Repository `HEAD` | The latest committed transaction on this instance, across all targets and changes |

A transaction records the previous hash and the facts that took effect
together. These include published record IDs and publication times, target
advances, queue changes with submitter, scope and expiry, request IDs and
original results. When [private changes](origin.md#private-changes) arrive,
commit the initial audience with the first records and track subsequent
audience updates in the same private history. Later, include redactions
and lifts. Replay applies recorded
outcomes. It never signs again, merges again or reevaluates old policy
decisions. Use the original acceptance bytes and detached signatures.

### Recording activity

**Decided, 24 December 2026.** Capture enough facts at publication to
explain each committed operation in [repository history](origin.md#full-repository-history)
and historical diffs. Record the operation ID, publication time, action,
affected records and outcome. Distinguish the authenticated initiator
from the executor when known. Use stable principal IDs and
[resolve display names](origin.md#display-names) when presenting history.
Leave unknown attribution explicit.

Link related operations when the cause is known. For example, a maintainer
requests a landing, a reviewer supplies the missing approval and a queue
worker lands the change. Preserve who requested it, who approved it, what
triggered the retry and which worker executed it. Keep those facts per
operation even if several operations share a durable write.

Derive history from committed outcomes. Failed attempts and diagnostics
belong in operational logs. Keep credentials out of history.

## Publishing a change

Origin separates immutable object storage from reading and atomically
comparing and swapping `HEAD`. Local repositories use a filesystem
`HEAD`. Hosted repositories use [SourceOrigin's database](#hosted-storage).

1. Give a multipart push a stable request ID and agree on the complete
   set to publish. Stage the parts resumably. Storing bytes makes nothing
   visible, even to someone who knows their hash.
2. Prepare expensive work concurrently. Serialize final publication per
   repository. Recheck the affected change heads, target, policy, evidence
   and other relevant preconditions. If an unrelated write advanced
   `HEAD`, retry internally against the new predecessor. Report an actual
   conflict if a condition the caller relied on changed.
3. Build one transaction for the complete push, including its outcome
   and receipt. It may [publish alongside other operations](#adaptive-group-commit).
4. Make all required objects and transactions durable at both hosted
   destinations. Atomically replace the expected `HEAD` with the last
   transaction hash. A failed comparison publishes nothing from that
   attempt.
5. Confirm success only after durable publication. A retry of the same
   request returns the original result, even if later writes have advanced
   `HEAD`. Never reuse a receipt for different input. If the result cannot
   be confirmed, say so and keep the request ID for reconciliation.

Pending submissions stay separate. [Public triage](triage.md#storage-and-admission)
uses best-effort storage. [Private submission](triage.md#security-triage)
retention remains open. Admission follows the full publication protocol.

## Adaptive group commit

**Decided, 24 December 2026.** Keep one immutable `Transaction` per
logical operation. Share the cost of publication when work accumulates.

1. When the publisher is idle, start the first ready operation immediately.
   Never wait on a batching timer. While that publication is in flight,
   prepare more work concurrently.
2. Take a bounded group of ready operations for the next publication.
   Start from the committed tip. Validate each operation in order against
   the state produced by earlier accepted operations, including changes
   to policy, evidence and heads. Exclude rejected operations and
   reevaluate their dependents without the rejected effects.
3. Link the accepted transactions in order, starting at the old tip.
   Each keeps its own effects, attribution, causal links and retry receipt.
   Make every transaction and dependency durable before publication.
   A shared metadata pack is optional and has no authority over membership.
4. Compare and swap `HEAD` once from the old tip to the last transaction.
   Readers see the old state or the complete new state. They never see
   an intermediate tip, including while the index catches up.
5. If the swap outcome is uncertain, reconcile each request against its
   committed receipt before retrying. Later publications may already have
   moved `HEAD` again. Return each operation's original result.

For example, if the first operation withdraws an approval, a later
landing in the same group must account for that withdrawal. An unrelated
push can still publish. Keep one acceptance per landed stack step and
leave any waiting remainder in the queue.

Use measurements to set group limits and how many ready steps to land
from the front of a stack. Defer speculative pipelining.

### Publication boundaries

**Decided, 24 December 2026.** Include `ends_publication: bool` in the
canonical bytes of every immutable `Transaction`. Set it before hashing.
Mark the last transaction of each atomic group `true`, including a
singleton. Mark all earlier transactions in the group `false`.
Only a transaction marked `true` may become `HEAD`.

For example, publish A alone, then B and C together. The flags in
order are `true`, `false`, `true`. Replay can reconstruct the state
after B. B committed with C, but only A and C were published tips.
The flags cannot tell whether a particular reader observed either tip.

Interpret flags only on the chain reachable from trusted `HEAD`.
An unreachable candidate marked `true` proves nothing about publication.
The chain and flags suffice for audit after deleting SQLite. No separate
group record or authority is needed.

## Publishing a landing

**Decided, 24 December 2026.** A repository may publish **at most one
successor for each target and predecessor**. An absent predecessor means
genesis, so the same rule applies to the first acceptance of each target.
Competing candidates may be signed internally. Only a landing effect on
the committed `HEAD` chain may advance a target or supply a signature.

1. Encode the canonical acceptance without a signature. Hash those bytes
   for the immutable acceptance ID. Sign the canonical acceptance so a
   client can verify it independently of the private transaction.
2. Record the acceptance ID and exact detached signature together in the
   private landing transaction. Include the target advance, queue outcome
   and original receipt. Keep one acceptance per landed stack step and
   preserve any waiting remainder.
3. Make the acceptance, transaction and all required dependencies durable.
   Publish once by comparing and swapping `HEAD`. There is no signing
   reservation or second publication. After a lost race, check the
   committed predecessor again. Never publish a competing successor by
   simply retrying against the new repository tip.
4. Give authorized clients the committed acceptance and detached signature.
   Keep the private transaction out of the portable response. Rebuild
   SQLite's acceptance-to-signature lookup solely from committed effects.
   Replay requires no signer and preserves the exact signature and receipt.

Resume queue work from committed state. A failed queue retry cannot undo
or turn an acknowledged evidence submission into a failure.

**Accepted trade-off.** Someone with raw read access to staging or object
storage could recover a valid signature for an unpublished candidate.
Signature verification alone cannot establish publication. All repository
interfaces must check committed membership and current access, even for
a caller who already knows an object's hash.

### Publication tests

1. Race two distinct signed successors for one predecessor. Repeat with
   two genesis candidates on the same target. Require one published
   winner in each race. Separately, crash after durable staging but
   before the swap and verify that the previous tip still stands.
2. Delete SQLite and rebuild without a signing key. Compare the winner's
   bytes, signature, chain and receipt. Confirm the losing and interrupted
   candidates' signatures and unpublished objects remain inaccessible by
   hash, sync, events, export and history, both before and after the rebuild.
3. Drop the reply after a successful swap. Advance the repository, then
   retry with the original request ID. Return the exact committed result
   without signing again or advancing the target twice.
4. Hold one publication in flight while several operations become ready.
   Include a policy change, an operation it disallows, a dependent and an
   independent push. Verify the next group against that order. Crash on
   either side of the swap and rebuild. Readers must see none or all of
   the accepted operations, with a separate receipt for each.
5. Publish a singleton followed by a group. Leave a losing candidate
   marked `true` in storage. Delete SQLite and verify that replay recovers
   exactly the published tips and all committed intermediate operations.
   Reject an attempted swap to a transaction marked `false`.

## Hosted storage

- **Origin** owns transaction semantics, generic storage interfaces,
  replay, verification, the protocol, CLI and SDK.
- **SourceOrigin** owns the hosted adapters, database, deployment, operating
  policy and recovery. One writable host uses a local disk and a separate,
  independent object store. Keep the provider interchangeable. If either
  destination cannot durably store required objects, wait or fail without
  publishing. Never acknowledge a primary-only write.
- **piqueld** owns environment backups, restores and scheduled drills.
  Keep stopped-volume backups and retain immutable encrypted historical
  backups. Use the Pi only for those backups. Its connection is unsuitable
  for synchronous publication. Mount the private authority key as a
  piqueld secret and keep an offline recovery copy.

The platform stores hosted `HEAD` in its PostgreSQL database.
`apps/origin-host` uses the [private API](origin.md#catalog-access) to
read and conditionally advance it. Only `apps/sourceorigin` accesses SQL.
Origin assumes that a successful swap is durable.

**Required before cutover.** Every acknowledged hosted PostgreSQL
`HEAD` update must survive loss of the primary database. Independently
protect each commit and prove recovery in the [loss drill](#cutover-tests).
Periodic dumps leave a gap between backups. Infrastructure design and
implementation are deferred.

A valid older `HEAD` can omit acknowledged work. A bucket can contain
several valid successors uploaded before failed swaps. Neither listing
objects nor checking signatures proves which tip committed. If the latest
trusted tip cannot be established, keep writes disabled.

## What each instance must retain

**Decided, 24 December 2026.** An instance is complete when it can
account for everything it has committed to retain. Include the independent
roots of every workspace sharing the store. A shallow clone and the
hosting authority can have different obligations for the same repository.

| Category | Recovery rule |
| --- | --- |
| Authoritative metadata | Preserve the committed transaction chain and durable workspace state needed to reconstruct the instance's obligations. |
| Required content | Preserve all bytes required by any live root. Missing or corrupt required data is damage, even if a remote might have a copy. |
| Disposable cached bytes | Remotely recoverable content outside those obligations may be evicted. Reading it again may require connectivity. |

Record durable roots and follow their references. Scope each exception
to the history, snapshot or subtree it covers. A shallow history boundary,
a deferred snapshot and a withheld subtree each explain a specific
omission. An exception under one root cannot cancel another root's
requirement for the same bytes. Reconstruct these obligations without
SQLite or a second authoritative inventory of individual objects.

Never infer an exception from missing bytes. A hosted repository must
still make all required data durable at [both destinations](#hosted-storage)
before publication. Losing a required copy cannot turn it into a cache.

### Downloads and access

Downloading a remotely recoverable historical snapshot for an already
known record populates the cache by default. Filling or evicting that
cache leaves `HEAD` unchanged. An explicit request to keep content
offline makes it required. Publishing a newly learned record still uses
an [ordinary transaction](#publishing-a-change).

Possession grants no access. Check the caller's permissions for the
requested path and workspace even when another workspace has already
downloaded or retained identical bytes.

### Local edits and active workspaces

**Decided.** When recording a local edit, retain enough to inspect and
recover the change offline. Keep the revision and its metadata, the trees
needed to represent and inspect the change, and its locally authored
dependencies. Keep each changed file's original and resulting contents
where they exist. An addition has only a result and a deletion only an
original.

These requirements apply even when Origin reuses cached bytes. For
example, restoring an older version of a file can record a revision
without writing a new blob. The restored bytes become required when
the edit is recorded and follow the [post-push policy](#local-retention-after-a-push).

Each active workspace independently protects its **current and immediately
previous checkouts**. Retain the materialized content and needed bases of
both so the last switch can be undone offline. Releasing a revision leaves
these workspace requirements intact.

After switching from A to B to C, the workspace protects C and B.
Offline access to older remote checkouts such as A is best effort.
Only remotely recoverable bytes that no other root requires become
eligible for eviction. Preserve local edits, pins and other workspaces'
requirements. Undo still enforces [file permissions](#downloads-and-access)
and [redactions](#expiry-and-redaction).

Do not automatically download the whole repository for an edit. Unchanged,
remotely recoverable content outside all live requirements stays eligible
for eviction. Explicit [offline pins](#offline-pins) can retain more.

### Offline pins

**Decided.** Pins belong to the local repository instance. Origin
automatically refreshes them as it learns of new revisions or acceptances
through fetch, pull, active event subscriptions or other sources.
This requires neither a `--follow` option nor a background daemon.

| Pin | What happens when Origin learns of an update |
| --- | --- |
| Target such as `main` | Follow the target's latest acceptance. |
| Change | Fetch every visible head and its readable snapshot. When the heads converge, follow the converged revision. |
| Acceptance | Keep the exact acceptance even when its target advances. |
| Revision | Keep the exact revision even when its change advances. |

Keep the last complete selection usable offline until the entire new
set is ready. If a change splits into two visible heads and the second
download fails, the previous selection remains protected.
Enforce current [access](#downloads-and-access) and [redactions](#expiry-and-redaction)
throughout. Refreshing a pin never switches a working copy or merges work.

Pins last until the user explicitly removes them. Landing or abandoning
a change, removing a workspace and running low on disk space all leave
pins intact. Unpinning releases only that pin's requirement. Eviction is
separate. After a refresh or release, keep everything still required by
other pins, workspaces or local edits. A change pin alone does not keep
every earlier revision.

**Deferred.** Temporary pins. The CLI and encoding of retention obligations
remain unspecified.

### Local retention after a push

**Default.** Locally authored work remains required locally after a
successful push until the user explicitly releases it.

**Opt-in storage saving.** Origin may release the local obligation for
exactly the work the remote confirms it has [durably published](#publishing-a-change).
Staging, transmitting bytes, submitting to triage or receiving an uncertain
result releases nothing. If the reply is lost, keep the work required
until the original request ID resolves to a committed success receipt.

Under either policy, preserve every independent requirement. A workspace,
an offline pin or an unpushed edit may still need the same object. Only
bytes no longer required by any root become eligible for eviction.
Releasing an obligation does not delete the bytes. Persist the decision
so a [rebuild](#rebuilding-the-store) recovers it without SQLite.

### Expiry and redaction

When an attachment expires, record the release of that one reference.
Keep the statement and its payload hash. Several releases can be batched.
If another statement or a revision description still requires those
bytes, retain them. Physical garbage collection remains deferred.

Enforce [redactions](origin.md#erasing-content) whenever serving content,
including cached bytes and restored backups. Before reopening a restored
store, apply the original retention times and replay committed redactions,
lifts and deliberate reintroductions in order. A stale cache entry,
restoring a backup or rebuilding SQLite never counts as reintroduction.
After a lift alone, keep erased content unavailable even if a copy of
the bytes survives.

## Rebuilding the store

Packs are a physical optimization. Pack metadata separately from bulk file
content and include object kinds in pack indexes so recovery can fetch
metadata in parallel. Object locations must be discoverable without
SQLite. Repacking, physical write batching and compression preserve
all logical IDs.

1. Start at trusted `HEAD`. Require `ends_publication = true` at that tip.
   Follow and verify predecessor links backward, then replay forward into
   an empty SQLite index. Restore [publication boundaries](#publication-boundaries)
   from the committed chain. Ignore unreachable uploads. Fail closed if
   the tip is intermediate or required history is missing or corrupt.
2. For catch-up, stop the backward walk at a verified indexed ancestor.
   If the local index cannot be trusted, discard it and rebuild.
3. Reconstruct [retention obligations](#what-each-instance-must-retain)
   from committed history and workspace roots. Check required content
   against those obligations. Block writes if required data is missing
   or corrupt.
4. Verify the pinned genesis, signed target chains, change heads, queue
   and receipts. Check the index against the trusted tip before serving
   the recovered state.

**Deferred.** Measure real rebuilds before adding checkpoints, persistent
metadata trees or another transaction index. The local synthetic test
supports waiting. It does not predict production performance.

When physical garbage collection arrives, trace from `HEAD` and all live
roots, including workspace state. Protect in-flight uploads and preserve
immutable historical backups.

## Sync and local work

Each instance records what it learned. Clone, fetch and push exchange
only authorized portable records and their required objects. Ordinary
sync, events and history queries must reveal no private transaction IDs,
sequence gaps or other clues about hidden activity. Enforce current access
even for questions about the past. Reserve exact transaction history
transfer for trusted backup, migration and restore.

The [full-history grant](origin.md#full-repository-history) permits
queries on the authority. It does not expand what clone, fetch, push
or event subscriptions disclose. Keep [event cursor keys](origin.md#resuming-a-subscription)
outside SQLite so rebuilding the index does not discard them.

Checkout and undo have lightweight, independent histories per workspace.
Navigation never advances repository `HEAD`. Local snapshots stay local
until pushed. A clone can start at the tips and cannot replace a backup.

## Cutover tests

Use a disposable repository. Record expected IDs and receipts outside
the host for comparison only. Never use them as recovery inputs.

1. Take a stopped-volume backup. Then push several changes, leave a draft
   with review and CI statements, land policy and code changes and leave
   part of a stack waiting.
2. Interrupt multipart uploads, signing and publication. Drop a successful
   reply, advance the repository and retry the original request. Check for
   one result and no duplicate landing. Simulate an unavailable destination
   and verify there is no primary-only success.
3. Fence the former writer and discard the primary volume and SQLite
   index. Simulate loss of the primary database. Test a missing tail,
   wrong identity, a corrupt dependency and a stale but valid database
   restore. Each must block writes until recovery is verified.
4. Restore the environment and key on fresh volumes. Recover the
   independently protected `HEAD` and rebuild through that tip. Run
   `origin verify`. Compare original IDs, bytes, draft files, reviews,
   CI statements, signed chains, queue state and receipts. Confirm
   staged uploads stayed invisible.
5. Clone, fetch and land again. Verify the new acceptances extend the same
   recovered chains. Repeat with piqueld's scheduled drills (PQD-88).

Measure concurrent agent pushes, publication latency and throughput,
cold rebuild, catch-up and fetch under normal and degraded networks.
Inject process, disk and network failures. Measure group commit against
individual publication with the same durability guarantees.

Also pass the [agent rehearsal](roadmap.md#agent-workflow-rehearsal)
and prove a repair build from the [one-way Git mirror](origin.md#the-git-mirror).
The mirror preserves landed source for repairs. It omits unlanded work,
policy history and signatures.
