# Publication and recovery

**Decided, 23 December 2026.** A hosted repository must survive the loss
of its primary volume without losing any acknowledged write. This includes
an unlanded draft, its reviews and the result of a request whose reply was
lost. Keep GitHub authoritative until the [cutover tests](#cutover-tests)
pass.

## What makes a write visible

Each repository instance has one mutable `HEAD`. Its value is the hash of
the latest immutable, canonically encoded `Transaction` object. Following
predecessor hashes reaches the first transaction. This chain is the
publication history. It needs no separate log, sequence numbers, segments
or stored metadata trees.

| Value | What it identifies |
| --- | --- |
| First published policy acceptance ID | The [repository identity](origin.md#a-repositorys-identity) pinned across clones and restores |
| Revision or statement ID | One portable record, independent of how each instance learned about it |
| Acceptance ID | Hash of the unsigned canonical acceptance bytes for one landing step |
| Repository `HEAD` | The latest committed transaction on this instance, across all targets and changes |

A transaction records the previous hash and the facts that took effect
together. These include published record IDs and publication times, target
advances, queue changes with submitter, scope and expiry, request IDs and
original results. Later, include redactions. Replay applies recorded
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
3. Build the transaction with the outcome and receipt. Make every new
   required object, including the transaction itself, durable at both
   hosted destinations before attempting publication.
4. Atomically replace the expected `HEAD` with the transaction hash. This
   publishes the entire agreed set at once. A failed comparison publishes
   nothing from that attempt. Reconcile against committed history before
   retrying an uncertain outcome.
5. Confirm success only after durable publication. A retry of the same
   request returns the original result, even if later writes have advanced
   `HEAD`. Never reuse a receipt for different input. If the result cannot
   be confirmed, say so and keep the request ID for reconciliation.

[Pending triage](triage.md#storage-and-admission) stays separate and
best effort. Admission follows the full publication protocol.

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

**Open.** Group commit may share a durable write while retaining each
operation, its preconditions and its result. Benchmark it before settling
batch size or how much of a ready queue prefix to publish.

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

## Rebuilding the store

Packs are a physical optimization. Pack metadata separately from bulk file
content and include object kinds in pack indexes so recovery can fetch
metadata in parallel. Object locations must be discoverable without
SQLite. Repacking, batching and compression preserve all logical IDs.

1. Start at trusted `HEAD`. Follow and verify predecessor links backward,
   then replay forward into an empty SQLite index. Ignore unreachable
   uploads. Fail closed if required history is missing or corrupt.
2. For catch-up, stop the backward walk at a verified indexed ancestor.
   If the local index cannot be trusted, discard it and rebuild.
3. Verify the pinned genesis, signed target chains, published objects,
   change heads, queue and receipts. Check the index against the trusted
   tip before serving the recovered state.

**Deferred.** Measure real rebuilds before adding checkpoints, persistent
metadata trees or another transaction index. The local synthetic test
supports waiting. It does not predict production performance.

Defer garbage collection. Eventually trace from `HEAD` and all live roots,
including workspace state, and protect in-flight uploads. Apply retention
and redactions even after restoring an older backup. Keep immutable
historical backups and prevent restored redacted content from resurfacing.

## Sync and local work

Each instance records what it learned. Clone, fetch and push exchange
only authorized portable records and their required objects. Ordinary
sync, events and history queries must reveal no private transaction IDs,
sequence gaps or other clues about hidden activity. Enforce current access
even for questions about the past. Reserve exact transaction history
transfer for trusted backup, migration and restore.

The [full-history grant](origin.md#full-repository-history) permits
queries on the authority. It does not expand what clone, fetch, push
or event subscriptions disclose. The [event cursor](origin.md#events-and-cursors)
design remains open.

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
